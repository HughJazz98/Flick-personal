#include "fet_compressor.h"

#include <algorithm>
#include <cmath>

namespace fetdsp {
namespace {

inline float dbToLin(float db) { return std::pow(10.0f, db / 20.0f); }
inline float linToDb(float v) { return 20.0f * std::log10(std::max(v, 1e-6f)); }
inline float onePole(double seconds, double fs) {
  return static_cast<float>(1.0 - std::exp(-1.0 / (std::max(seconds, 1e-7) * fs)));
}

struct RatioShape { float threshold, knee, ratio, colour; };

// The detector reads hotter than the displayed threshold, like the 1176's
// side-chain gain. Calibrated so PittPlayer's defaults on a -18.5 LUFS track
// give ~8-10 dB reduction in quiet passages and ~13-15 dB in loud ones,
// matching PittPlayer's own meter.
constexpr float kDetectorGainDb = 7.0f;

// Ratio buttons move threshold and knee as well as slope (the screenshot says
// "Sets the threshold line and hardness"). Values are first guesses, to be
// tuned against PittPlayer by ear and with its gain-reduction readout.
RatioShape shapeFor(FetRatio r) {
  switch (r) {
    case FetRatio::R4:  return {-18.0f, 6.0f, 4.0f, 1.0f};
    case FetRatio::R8:  return {-16.0f, 4.5f, 8.0f, 1.1f};
    case FetRatio::R12: return {-14.0f, 3.0f, 12.0f, 1.2f};
    case FetRatio::R20: return {-12.0f, 2.0f, 20.0f, 1.3f};
    case FetRatio::All: return {-20.0f, 9.0f, 16.0f, 3.0f};  // soft, wide, dirtiest
  }
  return {-18.0f, 6.0f, 4.0f, 1.0f};
}

}  // namespace

void FetCompressor::prepare(double sampleRate, int channels, int oversampleFactor) {
  fs_ = sampleRate;
  channels_ = channels;
  factor_ = oversampleFactor;
  fsOs_ = sampleRate * oversampleFactor;
  os_.prepare(sampleRate, channels, oversampleFactor);
  prevCore_.assign(channels, 0.0f);
  dcX_.assign(channels, 0.0f);
  dcY_.assign(channels, 0.0f);
  dcCoef_ = static_cast<float>(std::exp(-2.0 * M_PI * 5.0 / fs_));  // 5 Hz DC blocker
  osBuf_.assign(channels, std::vector<float>(oversampleFactor, 0.0f));
  updateCoefficients();
  reset();
}

void FetCompressor::setParams(const FetParams& p) {
  p_ = p;
  updateCoefficients();
}

void FetCompressor::reset() {
  grFast_ = grSlow_ = grOut_ = 0.0f;
  std::fill(prevCore_.begin(), prevCore_.end(), 0.0f);
  std::fill(dcX_.begin(), dcX_.end(), 0.0f);
  std::fill(dcY_.begin(), dcY_.end(), 0.0f);
  os_.reset();
}

void FetCompressor::updateCoefficients() {
  const RatioShape s = shapeFor(p_.ratio);
  thresholdDb_ = s.threshold;
  kneeDb_ = s.knee;
  slope_ = s.ratio - 1.0f;  // feedback detector: effective ratio = 1 + slope
  colourAmount_ = s.colour * p_.colour;

  const double attack = std::clamp(p_.attackUs, 20.0f, 800.0f) * 1e-6;
  const double release = std::clamp(p_.releaseMs, 50.0f, 1100.0f) * 1e-3;
  aAtt_ = onePole(attack, fsOs_);
  aRel_ = onePole(release, fsOs_);
  // Two-stage release: a slow stage charges during long loud passages and
  // makes the recovery after them gentler, so it doesn't pump.
  aCharge_ = onePole(0.8, fsOs_);
  aSlowRel_ = onePole(std::clamp(release * 5.0, 0.6, 4.0), fsOs_);

  inGain_ = dbToLin(p_.inputDb);
  makeupDb_ = p_.autoMakeup ? solveMakeup() : 0.0f;
  outGain_ = dbToLin(makeupDb_ + p_.outputDb);
}

float FetCompressor::staticGr(float levelDb) const {
  const float over = levelDb + kDetectorGainDb - thresholdDb_;
  const float half = 0.5f * kneeDb_;
  if (over <= -half) return 0.0f;
  if (over < half) {
    const float t = over + half;
    return slope_ * t * t / (2.0f * kneeDb_);
  }
  return slope_ * over;
}

// Steady-state: input level L (after Input gain) gives output O where
// O = L - staticGr(O). Makeup restores a 0 dBFS source peak to 0 dBFS.
float FetCompressor::solveMakeup() const {
  const float L = p_.inputDb;
  float lo = -60.0f, hi = L;
  for (int i = 0; i < 60; ++i) {
    const float mid = 0.5f * (lo + hi);
    if (mid + staticGr(mid) > L) hi = mid; else lo = mid;
  }
  return -0.5f * (lo + hi);
}

void FetCompressor::process(float* const* ch, int frames) {
  const float c2 = 0.08f * colourAmount_;   // JFET: 2nd harmonic, grows with gain reduction
  const float c3 = 0.03f * colourAmount_;   // gentle odd-order from the amp stage
  for (int n = 0; n < frames; ++n) {
    for (int c = 0; c < channels_; ++c) os_.up(c, ch[c][n] * inGain_, osBuf_[c].data());

    for (int k = 0; k < factor_; ++k) {
      // Linked feedback detector: loudest channel of the previous output sample.
      float det = 0.0f;
      for (int c = 0; c < channels_; ++c) det = std::max(det, std::fabs(prevCore_[c]));
      const float target = staticGr(linToDb(det));

      grFast_ += (target - grFast_) * (target > grFast_ ? aAtt_ : aRel_);
      grSlow_ += (grFast_ - grSlow_) * (grFast_ > grSlow_ ? aCharge_ : aSlowRel_);
      const float gr = std::max(grFast_, grSlow_);
      const float g = dbToLin(-gr);
      const float grNorm = std::min(gr / 20.0f, 1.0f);

      for (int c = 0; c < channels_; ++c) {
        const float x = osBuf_[c][k];
        float y = x * g;
        prevCore_[c] = y;
        y += c2 * grNorm * y * y;  // asymmetric, more as the FET pinches down
        y -= c3 * y * y * y;
        osBuf_[c][k] = p_.delta ? (x - y) : y;
      }
      grOut_ = gr;
    }

    for (int c = 0; c < channels_; ++c) {
      float y = os_.down(c, osBuf_[c].data());
      // DC blocker (the even-order colour adds a small, moving DC offset)
      const float out = y - dcX_[c] + dcCoef_ * dcY_[c];
      dcX_[c] = y;
      dcY_[c] = out;
      ch[c][n] = out * (p_.delta ? 1.0f : outGain_);
    }
  }
}

}  // namespace fetdsp
