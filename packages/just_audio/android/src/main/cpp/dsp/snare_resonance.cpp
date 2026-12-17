#include "snare_resonance.h"

#include <algorithm>
#include <cmath>

namespace fetdsp {
namespace {
constexpr double kFloor = 1e-7;
constexpr double kPairWindow = 0.015;  // body and wire onsets must land within 15 ms
constexpr double kRefractory = 0.06;   // one hit per 60 ms at most (16th-note blasts reach ~70 ms)
constexpr double kConfirm = 0.025;     // wait this long after the onset before deciding
constexpr double kWireSustain = 0.45;  // wire buzz must still be at >= 45% of its peak (about -7 dB)
constexpr double kHold = 0.060;        // boost fully open for 60 ms after the hit
constexpr double kHistory = 0.40;      // seconds of mono signal kept for tuning
constexpr double kPostStart = 0.025, kPostEnd = 0.145, kPreStart = -0.130, kPreEnd = -0.010;
constexpr int kLockHits = 12;          // isolated hits needed before the ring frequency is trusted
constexpr double kLockProminenceDb = 3.0;

inline double coef(double seconds, double fs) { return 1.0 - std::exp(-1.0 / (seconds * fs)); }
inline double db(double v) { return 20.0 * std::log10(std::max(v, kFloor)); }

// Goertzel power of x[0..n) at frequency f, Hann-windowed.
double goertzelPower(const float* x, int n, double f, double fs) {
  const double w = 2.0 * M_PI * f / fs, c = 2.0 * std::cos(w);
  double s1 = 0.0, s2 = 0.0;
  for (int i = 0; i < n; ++i) {
    const double hann = 0.5 - 0.5 * std::cos(2.0 * M_PI * i / (n - 1));
    const double s = x[i] * hann + c * s1 - s2;
    s2 = s1;
    s1 = s;
  }
  return s1 * s1 + s2 * s2 - c * s1 * s2;
}
}  // namespace

void SnareResonance::prepare(double sampleRate, int channels) {
  fs_ = sampleRate;
  channels_ = std::clamp(channels, 1, 2);
  bodyHp_.highpass(fs_, 150.0, 0.7071);
  bodyLp_.lowpass(fs_, 350.0, 0.7071);
  wireHp_.highpass(fs_, 2500.0, 0.7071);
  wireLp_.lowpass(fs_, std::min(8000.0, 0.45 * fs_), 0.7071);
  kickLp_.lowpass(fs_, 90.0, 0.7071);
  cAtk_ = coef(0.0005, fs_);
  cRelFast_ = coef(0.030, fs_);
  cAtkSlow_ = coef(0.040, fs_);
  cRelSlow_ = coef(0.300, fs_);
  cGateAtk_ = coef(0.003, fs_);
  history_.assign(static_cast<size_t>(kHistory * fs_), 0.0f);
  // reserve the analysis windows now: nothing allocates on the audio thread later
  post_.reserve(static_cast<size_t>((kPostEnd - kPostStart) * fs_) + 2);
  pre_.reserve(static_cast<size_t>((kPreEnd - kPreStart) * fs_) + 2);
  setupBins();
  setParams(p_);
  reset();
}

void SnareResonance::setupBins() {
  const double lo = 130.0, hi = 700.0;
  const double ratio = std::pow(hi / lo, 1.0 / (kBins - 1));
  for (int k = 0; k < kBins; ++k) binHz_[k] = lo * std::pow(ratio, k);
}

void SnareResonance::setParams(const SnareParams& p) {
  p_ = p;
  p_.amountDb = std::clamp(p_.amountDb, 0.0f, 12.0f);
  p_.lengthMs = std::clamp(p_.lengthMs, 50.0f, 600.0f);
  p_.q = std::clamp(p_.q, 2.0f, 12.0f);
  p_.manualHz = std::clamp(p_.manualHz, 120.0f, 800.0f);
  p_.sensitivity = std::clamp(p_.sensitivity, 0.0f, 1.0f);
  cGateRel_ = coef(p_.lengthMs * 1e-3, fs_);
  choose();  // the Body/Ring choice applies straight away
  if (!p_.autoTune) f0_ = p_.manualHz;
  else if (lockedHz_ > 0.0f) f0_ = lockedHz_;
  coefCountdown_ = 0;
}

void SnareResonance::resetTuning() {
  for (int k = 0; k < kBins; ++k) avgDiff_[k] = 0.0;
  analysedHits_ = 0;
  lockedHz_ = bodyHz_ = ringHz_ = 0.0f;
  prominenceDb_ = 0.0f;
  analysisPending_ = analysisRunning_ = false;
}

void SnareResonance::reset() {
  bodyHp_.reset(); bodyLp_.reset(); wireHp_.reset(); wireLp_.reset(); kickLp_.reset();
  bodyFast_ = bodySlow_ = wireFast_ = wireSlow_ = kickFast_ = kickSlow_ = 0.0;
  sample_ = 0;
  lastBodyOnset_ = lastWireOnset_ = lastHit_ = -1000000;
  bodyAbove_ = wireAbove_ = false;
  candidate_ = false;
  std::fill(history_.begin(), history_.end(), 0.0f);
  histPos_ = 0;
  analysisPending_ = analysisRunning_ = false;
  peak_[0].reset(); peak_[1].reset();
  gainDb_ = envelope_ = 0.0;
  holdLeft_ = 0;
  coefCountdown_ = 0;
  updatePeakCoefs(0.0);
}

void SnareResonance::updatePeakCoefs(double gainDb) {
  const double A = std::pow(10.0, gainDb / 40.0);
  const double w = 2.0 * M_PI * std::min(f0_, 0.45 * fs_) / fs_, c = std::cos(w), s = std::sin(w);
  const double alpha = s / (2.0 * p_.q);
  const double a0 = 1.0 + alpha / A;
  for (auto& b : peak_) {
    b.b0 = (1.0 + alpha * A) / a0;
    b.b1 = -2.0 * c / a0;
    b.b2 = (1.0 - alpha * A) / a0;
    b.a1 = -2.0 * c / a0;
    b.a2 = (1.0 - alpha / A) / a0;
  }
}

void SnareResonance::startAnalysis(long long hitSample) {
  pendingHit_ = hitSample;
  analysisAt_ = hitSample + static_cast<long long>(kPostEnd * fs_) + 1;
  analysisPending_ = true;
}

// Copies a window [from, to) (absolute sample indices) out of the ring buffer.
static void copyWindow(const std::vector<float>& hist, int histPos, long long now,
                       long long from, long long to, std::vector<float>& out) {
  const long long n = to - from;
  out.resize(static_cast<size_t>(std::max<long long>(0, n)));
  const long long size = static_cast<long long>(hist.size());
  for (long long i = 0; i < n; ++i) {
    const long long age = now - (from + i);  // 1 = most recent sample
    long long idx = histPos - age;
    while (idx < 0) idx += size;
    out[static_cast<size_t>(i)] = hist[static_cast<size_t>(idx % size)];
  }
}

void SnareResonance::stepAnalysis(int binsThisCall) {
  if (nextBin_ == 0) {
    copyWindow(history_, histPos_, sample_, pendingHit_ + static_cast<long long>(kPostStart * fs_),
               pendingHit_ + static_cast<long long>(kPostEnd * fs_), post_);
    copyWindow(history_, histPos_, sample_, pendingHit_ + static_cast<long long>(kPreStart * fs_),
               pendingHit_ + static_cast<long long>(kPreEnd * fs_), pre_);
  }
  const int end = std::min(kBins, nextBin_ + binsThisCall);
  for (int k = nextBin_; k < end; ++k) {
    const double a = goertzelPower(post_.data(), static_cast<int>(post_.size()), binHz_[k], fs_);
    const double b = goertzelPower(pre_.data(), static_cast<int>(pre_.size()), binHz_[k], fs_);
    diffThisHit_[k] = 10.0 * std::log10((a + 1e-12) / (b + 1e-12));
  }
  nextBin_ = end;
  if (nextBin_ >= kBins) finishAnalysis();
}

void SnareResonance::finishAnalysis() {
  analysisRunning_ = false;
  nextBin_ = 0;
  // Remove this hit's broadband rise (the wires' noise, the whole kit getting
  // louder) so only peaks that stick out count.
  double sorted[kBins];
  std::copy(diffThisHit_, diffThisHit_ + kBins, sorted);
  std::nth_element(sorted, sorted + kBins / 2, sorted + kBins);
  const double median = sorted[kBins / 2];
  ++analysedHits_;
  // Plain mean over the first 25 isolated hits, then a slow moving average (a song's
  // snare sound doesn't change, and a short memory lets a few odd hits pull it off).
  const double alpha = std::max(0.04, 1.0 / analysedHits_);
  for (int k = 0; k < kBins; ++k) {
    const double d = std::clamp(diffThisHit_[k] - median, -20.0, 30.0);
    avgDiff_[k] += (d - avgDiff_[k]) * alpha;
  }
  if (analysedHits_ < kLockHits) return;
  for (int k = 0; k < kBins; ++k) {
    const double l = avgDiff_[std::max(0, k - 1)], r = avgDiff_[std::min(kBins - 1, k + 1)];
    smooth_[k] = 0.25 * l + 0.5 * avgDiff_[k] + 0.25 * r;
  }
  // parabolic peak position between bins (log-frequency)
  auto refine = [&](int best) {
    double offset = 0.0;
    if (best > 0 && best < kBins - 1) {
      const double l = smooth_[best - 1], m = smooth_[best], r = smooth_[best + 1], den = l - 2.0 * m + r;
      if (den < 0.0) offset = std::clamp(0.5 * (l - r) / den, -0.5, 0.5);
    }
    return binHz_[best] * std::pow(binHz_[1] / binHz_[0], offset);
  };
  auto peakIn = [&](double lo, double hi) {
    int best = -1;
    for (int k = 0; k < kBins; ++k)
      if (binHz_[k] >= lo && binHz_[k] <= hi && (best < 0 || smooth_[k] > smooth_[best])) best = k;
    return best;
  };
  auto binOf = [&](double hz) {
    int best = 0;
    for (int k = 1; k < kBins; ++k)
      if (std::fabs(std::log(binHz_[k] / hz)) < std::fabs(std::log(binHz_[best] / hz))) best = k;
    return best;
  };

  // 1. the fundamental (body), 130-300 Hz, must stand clear of the median
  double body[kBins];
  int nBody = 0;
  for (int k = 0; k < kBins; ++k) if (binHz_[k] <= 300.0) body[nBody++] = smooth_[k];
  std::nth_element(body, body + nBody / 2, body + nBody);
  const int b = peakIn(130.0, 300.0);
  prominenceDb_ = static_cast<float>(smooth_[b] - body[nBody / 2]);
  if (prominenceDb_ < kLockProminenceDb) return;  // no clear snare yet
  bodyHz_ = static_cast<float>(refine(b));

  // 2. the ring mode, 1.5-1.85x the fundamental. Keep the current choice unless
  //    a new peak beats it by 1 dB, so it doesn't hop between close peaks.
  const double lo = std::max(300.0, 1.5 * bodyHz_), hi = std::min(700.0, 1.85 * bodyHz_);
  const int r = lo < hi ? peakIn(lo, hi) : -1;
  if (r >= 0) {
    const bool currentValid = ringHz_ >= lo && ringHz_ <= hi;
    if (!currentValid || smooth_[r] > smooth_[binOf(ringHz_)] + 1.0) ringHz_ = static_cast<float>(refine(r));
  }
  choose();
}

void SnareResonance::choose() {
  // Ring mode boosts nothing until a ring has been found (falling back to the
  // fundamental would boost toms early in a song).
  const float target = p_.range == SnareRange::Body ? bodyHz_ : ringHz_;
  if (target <= 0.0f) {
    lockedHz_ = 0.0f;
    return;
  }
  lockedHz_ = target;
  if (p_.autoTune) {
    f0_ = lockedHz_;
    coefCountdown_ = 0;
  }
}

void SnareResonance::process(float* const* ch, int frames) {
  // thresholds: sensitivity 0 -> 11 dB onsets needed, 1 -> 5 dB (lower than that and busy
  // passages keep the detector permanently "above", so it misses the snare's own onset)
  const double onsetDb = 11.0 - 6.0 * p_.sensitivity;
  const long long pair = static_cast<long long>(kPairWindow * fs_);
  const long long refractory = static_cast<long long>(kRefractory * fs_);
  const int holdSamples = static_cast<int>(kHold * fs_);
  const long long confirm = static_cast<long long>(kConfirm * fs_);
  const bool tuned = !p_.autoTune || lockedHz_ > 0.0f;

  for (int n = 0; n < frames; ++n) {
    const double mono = channels_ > 1 ? 0.5 * (ch[0][n] + ch[1][n]) : ch[0][n];
    history_[static_cast<size_t>(histPos_)] = static_cast<float>(mono);
    histPos_ = (histPos_ + 1) % static_cast<int>(history_.size());
    ++sample_;

    const double body = std::fabs(bodyLp_.run(bodyHp_.run(mono)));
    const double wire = std::fabs(wireLp_.run(wireHp_.run(mono)));
    const double kick = std::fabs(kickLp_.run(mono));
    bodyFast_ += (body - bodyFast_) * (body > bodyFast_ ? cAtk_ : cRelFast_);
    bodySlow_ += (body - bodySlow_) * (body > bodySlow_ ? cAtkSlow_ : cRelSlow_);
    wireFast_ += (wire - wireFast_) * (wire > wireFast_ ? cAtk_ : cRelFast_);
    wireSlow_ += (wire - wireSlow_) * (wire > wireSlow_ ? cAtkSlow_ : cRelSlow_);
    kickFast_ += (kick - kickFast_) * (kick > kickFast_ ? cAtk_ : cRelFast_);
    kickSlow_ += (kick - kickSlow_) * (kick > kickSlow_ ? cAtkSlow_ : cRelSlow_);

    const double bodyOn = db(bodyFast_) - db(bodySlow_);
    const double wireOn = db(wireFast_) - db(wireSlow_);
    // rising edges of each band's onset
    const bool bodyNow = bodyOn > onsetDb && bodyFast_ > 1e-4;
    const bool wireNow = wireOn > onsetDb && wireFast_ > 3e-5;
    if (bodyNow && !bodyAbove_) lastBodyOnset_ = sample_;
    if (wireNow && !wireAbove_) lastWireOnset_ = sample_;
    bodyAbove_ = bodyNow;
    wireAbove_ = wireNow;

    const bool paired = std::llabs(lastBodyOnset_ - lastWireOnset_) <= pair &&
                        sample_ - std::max(lastBodyOnset_, lastWireOnset_) <= pair;
    if (paired && !candidate_ && sample_ - lastHit_ > refractory) {
      candidate_ = true;
      candStart_ = std::min(lastBodyOnset_, lastWireOnset_);
      kickBase_ = kickSlow_;
      bodyBase_ = bodySlow_;
      kickMax_ = bodyMax_ = wirePeak_ = 0.0;
    }
    if (candidate_) {
      kickMax_ = std::max(kickMax_, kickFast_);
      bodyMax_ = std::max(bodyMax_, bodyFast_);
      wirePeak_ = std::max(wirePeak_, wireFast_);
      if (sample_ - candStart_ >= confirm) {
        candidate_ = false;
        const double bodyRise = bodyMax_ - bodyBase_, kickRise = kickMax_ - kickBase_;
        const bool notKick = bodyRise > kickRise;
        const bool wiresRing = wireFast_ >= kWireSustain * wirePeak_;
        if (notKick && wiresRing) {
          // a hit inside a pending analysis's windows spoils it (blast beats)
          if (analysisPending_ && candStart_ - pendingHit_ < static_cast<long long>(kPostEnd * fs_)) analysisPending_ = false;
          const bool isolated = candStart_ - lastHit_ > static_cast<long long>(-kPreStart * fs_);
          lastHit_ = candStart_;
          ++hits_;
          holdLeft_ = holdSamples;
          if (p_.autoTune && isolated && !analysisPending_ && !analysisRunning_) startAnalysis(candStart_);
        }
      }
    }

    // gate: open quickly on a hit, hold, then fade over the chosen length
    const double target = holdLeft_ > 0 ? 1.0 : 0.0;
    if (holdLeft_ > 0) --holdLeft_;
    envelope_ += (target - envelope_) * (target > envelope_ ? cGateAtk_ : cGateRel_);
    gainDb_ = tuned ? p_.amountDb * envelope_ : 0.0;

    if (--coefCountdown_ <= 0) {
      updatePeakCoefs(gainDb_);
      coefCountdown_ = 16;
    }
    for (int c = 0; c < channels_; ++c) {
      const double x = ch[c][n];
      const double y = peak_[c].run(x);
      ch[c][n] = static_cast<float>(p_.delta ? y - x : y);
    }

    if (analysisPending_ && sample_ >= analysisAt_) {
      analysisPending_ = false;
      analysisRunning_ = true;
      nextBin_ = 0;
    }
  }
  // spread the tuning analysis over several audio blocks
  if (analysisRunning_) stepAnalysis(12);
}

}  // namespace fetdsp
