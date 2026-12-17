#include "limiter.h"

#include <algorithm>
#include <cmath>

namespace fetdsp {

void Limiter::prepare(double sampleRate, int channels) {
  fs_ = sampleRate;
  channels_ = channels;
  lookahead_ = std::max(2, static_cast<int>(std::lround(0.0015 * sampleRate)));  // 1.5 ms
  delay_.assign(channels, std::vector<float>(lookahead_, 0.0f));
  need_.assign(lookahead_, 1.0);
  held_.assign(lookahead_, 1.0);
  setParams(p_);
  reset();
}

void Limiter::setParams(const LimiterParams& p) {
  p_ = p;
  p_.ceilingDb = std::clamp(p_.ceilingDb, -12.0f, 0.0f);
  p_.releaseMs = std::clamp(p_.releaseMs, 10.0f, 1000.0f);
  ceiling_ = std::pow(10.0f, p_.ceilingDb / 20.0f);
  releaseCoef_ = 1.0 - std::exp(-1.0 / (p_.releaseMs * 1e-3 * fs_));
}

void Limiter::reset() {
  for (auto& d : delay_) std::fill(d.begin(), d.end(), 0.0f);
  std::fill(need_.begin(), need_.end(), 1.0);
  std::fill(held_.begin(), held_.end(), 1.0);
  pos_ = 0;
  released_ = 1.0;
  boxSum_ = static_cast<double>(lookahead_);
  boxRefresh_ = 0;
  grDb_ = 0.0f;
}

void Limiter::process(float* const* ch, int frames) {
  const int L = lookahead_;
  double minGain = 1.0;
  for (int n = 0; n < frames; ++n) {
    // 1. gain this input sample needs
    float peak = 0.0f;
    for (int c = 0; c < channels_; ++c) peak = std::max(peak, std::fabs(ch[c][n]));
    need_[pos_] = peak > ceiling_ ? ceiling_ / peak : 1.0;

    // 2. minimum over the lookahead window (L is ~66 samples, a scan is cheap)
    double windowMin = 1.0;
    for (int k = 0; k < L; ++k) windowMin = std::min(windowMin, need_[k]);

    // 3. instant attack, exponential release
    released_ = windowMin < released_ ? windowMin : released_ + (windowMin - released_) * releaseCoef_;

    // 4. moving average over the same window
    boxSum_ += released_ - held_[pos_];
    held_[pos_] = released_;
    if (++boxRefresh_ >= 4096) {  // re-sum now and then so rounding never drifts
      boxRefresh_ = 0;
      boxSum_ = 0.0;
      for (double v : held_) boxSum_ += v;
    }
    const double gain = std::min(1.0, boxSum_ / L);
    minGain = std::min(minGain, gain);

    // 5. apply to the sample leaving the delay line (L-1 samples old)
    const int out = (pos_ + 1) % L;  // oldest slot
    for (int c = 0; c < channels_; ++c) {
      const float delayed = delay_[c][out];
      delay_[c][pos_] = ch[c][n];
      float y = gain >= 1.0 ? delayed : static_cast<float>(delayed * gain);
      ch[c][n] = std::clamp(y, -ceiling_, ceiling_);  // guards rounding only
    }
    pos_ = (pos_ + 1) % L;
  }
  grDb_ = static_cast<float>(-20.0 * std::log10(std::max(minGain, 1e-6)));
}

}  // namespace fetdsp
