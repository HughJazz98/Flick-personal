#include "psycho_bass.h"

#include <algorithm>
#include <cmath>

namespace fetdsp {
namespace {
// Harmonic balance: 2nd strongest, then 3rd, then 4th (as with a missing-
// fundamental bass enhancer). Amount 100% puts the 2nd harmonic at the level of
// the bass it came from.
constexpr double kW2 = 1.0, kW3 = 0.7, kW4 = 0.45;
constexpr double kAmplitudeFloor = 1e-7;
constexpr double kA1[4] = {0.6923878, 0.9360654322959, 0.9882295226860, 0.9987488452737};
constexpr double kA2[4] = {0.4021921162426, 0.8561710882420, 0.9722909545651, 0.9952884791278};

inline double allpassStage(double a, double x, double* xs, double* ys) {
  const double y = a * a * (x + ys[1]) - xs[1];
  xs[1] = xs[0]; xs[0] = x;
  ys[1] = ys[0]; ys[0] = y;
  return y;
}
}  // namespace

void Biquad::lowpass(double fs, double f, double q) {
  const double w = 2.0 * M_PI * f / fs, c = std::cos(w), s = std::sin(w), alpha = s / (2.0 * q);
  const double a0 = 1.0 + alpha;
  b0 = (1.0 - c) / 2.0 / a0; b1 = (1.0 - c) / a0; b2 = b0;
  a1 = -2.0 * c / a0; a2 = (1.0 - alpha) / a0;
}

void Biquad::highpass(double fs, double f, double q) {
  const double w = 2.0 * M_PI * f / fs, c = std::cos(w), s = std::sin(w), alpha = s / (2.0 * q);
  const double a0 = 1.0 + alpha;
  b0 = (1.0 + c) / 2.0 / a0; b1 = -(1.0 + c) / a0; b2 = b0;
  a1 = -2.0 * c / a0; a2 = (1.0 - alpha) / a0;
}

void HilbertPair::reset() {
  for (int k = 0; k < 4; ++k)
    for (int j = 0; j < 2; ++j) x1_[k][j] = y1_[k][j] = x2_[k][j] = y2_[k][j] = 0.0;
  delayed_ = 0.0;
}

void HilbertPair::run(double x, double& inPhase, double& quadrature) {
  double u = x, v = x;
  for (int k = 0; k < 4; ++k) u = allpassStage(kA1[k], u, x1_[k], y1_[k]);
  for (int k = 0; k < 4; ++k) v = allpassStage(kA2[k], v, x2_[k], y2_[k]);
  inPhase = delayed_;  // first path is delayed by one sample
  delayed_ = u;
  quadrature = v;
}

void PsychoBass::prepare(double sampleRate, int channels) {
  fs_ = sampleRate;
  channels_ = channels;
  design();
  reset();
}

void PsychoBass::setParams(const PsychoBassParams& p) {
  const bool redesign = p.cutoffHz != p_.cutoffHz;
  p_ = p;
  p_.amount = std::clamp(p_.amount, 0.0f, 1.0f);
  if (redesign) design();
}

void PsychoBass::design() {
  const double fc = std::clamp<double>(p_.cutoffHz, 30.0, 250.0);
  // 4th-order Butterworth = two biquads with these Qs
  lp_[0].lowpass(fs_, fc, 0.5412);
  lp_[1].lowpass(fs_, fc, 1.3066);
  hp_[0].highpass(fs_, fc, 0.5412);
  hp_[1].highpass(fs_, fc, 1.3066);
  top_.lowpass(fs_, std::min(fc * 6.0, 0.45 * fs_), 0.7071);
  decimation_ = std::max(1, static_cast<int>(std::lround(fs_ / 48000.0)));
}

void PsychoBass::reset() {
  for (auto& b : lp_) b.reset();
  for (auto& b : hp_) b.reset();
  top_.reset();
  hilbert_.reset();
  phaseCounter_ = 0;
  held_ = 0.0;
}

void PsychoBass::process(float* const* ch, int frames) {
  const double gain = p_.amount;
  for (int n = 0; n < frames; ++n) {
    const double mid = channels_ > 1 ? 0.5 * (ch[0][n] + ch[1][n]) : ch[0][n];
    const double bass = lp_[1].run(lp_[0].run(mid));

    // At high sample rates the phase network runs on every Nth sample (the
    // bass is already lowpassed, so nothing aliases) and its output is held.
    if (phaseCounter_ == 0) {
      double i, q;
      hilbert_.run(bass, i, q);
      const double amp = std::hypot(i, q);
      if (amp > kAmplitudeFloor) {
        const double c1 = i / amp, s1 = q / amp;
        const double c2 = c1 * c1 - s1 * s1, s2 = 2.0 * c1 * s1;
        const double c3 = c2 * c1 - s2 * s1;
        const double c4 = c2 * c2 - s2 * s2;
        held_ = amp * (kW2 * c2 + kW3 * c3 + kW4 * c4);
      } else {
        held_ = 0.0;
      }
    }
    if (++phaseCounter_ >= decimation_) phaseCounter_ = 0;
    const double h = top_.run(hp_[1].run(hp_[0].run(held_))) * gain;

    for (int c = 0; c < channels_; ++c) {
      ch[c][n] = p_.delta ? static_cast<float>(h) : static_cast<float>(ch[c][n] + h);
    }
  }
}

}  // namespace fetdsp
