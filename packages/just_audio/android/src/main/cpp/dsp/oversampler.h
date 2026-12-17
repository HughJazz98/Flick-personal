// Oversampler: cascaded 2x halfband stages (linear-phase FIR, Kaiser window).
// Factor 1, 2, 4 or 8. Only the effect running between up() and down() sees the
// high rate; the main signal stays at the source rate (same idea as PittPlayer).
#pragma once
#include <algorithm>
#include <cmath>
#include <vector>

namespace fetdsp {

inline double besselI0(double x) {
  double sum = 1.0, term = 1.0;
  for (int k = 1; k < 64; ++k) {
    const double t = x / (2.0 * k);
    term *= t * t;
    sum += term;
    if (term < 1e-14 * sum) break;
  }
  return sum;
}

// Halfband lowpass at fs_high/4. transitionNorm = full transition width in
// cycles/sample of the high rate. Length is 4K+3 so the edge taps are non-zero.
inline std::vector<double> designHalfband(double transitionNorm, double attenDb) {
  const double beta = attenDb > 50.0 ? 0.1102 * (attenDb - 8.7)
                                     : 0.5842 * std::pow(attenDb - 21.0, 0.4) + 0.07886 * (attenDb - 21.0);
  const double dw = 2.0 * M_PI * transitionNorm;
  const int needed = static_cast<int>(std::ceil((attenDb - 8.0) / (2.285 * dw))) + 1;
  int len = 3;
  while (len < needed) len += 4;
  const int c = (len - 1) / 2;
  std::vector<double> h(len);
  const double i0b = besselI0(beta);
  double sum = 0.0;
  for (int n = 0; n < len; ++n) {
    const int m = n - c;
    const double s = m == 0 ? 0.5 : std::sin(M_PI * m * 0.5) / (M_PI * m);
    const double r = 2.0 * n / (len - 1) - 1.0;
    const double w = besselI0(beta * std::sqrt(std::max(0.0, 1.0 - r * r))) / i0b;
    h[n] = s * w;
    sum += h[n];
  }
  for (double& v : h) v /= sum;  // unity DC gain
  return h;
}

// History buffer with doubled storage so reads are contiguous.
// data()[i] is the sample pushed i pushes ago (0 = newest).
class History {
 public:
  void init(int n) { n_ = n; buf_.assign(2 * n, 0.0f); pos_ = 0; }
  void push(float v) {
    pos_ = pos_ == 0 ? n_ - 1 : pos_ - 1;
    buf_[pos_] = v;
    buf_[pos_ + n_] = v;
  }
  const float* data() const { return buf_.data() + pos_; }
  void clear() { std::fill(buf_.begin(), buf_.end(), 0.0f); }
 private:
  std::vector<float> buf_;
  int n_ = 0, pos_ = 0;
};

class HalfbandStage {
 public:
  void init(const std::vector<double>& h, int channels) {
    len_ = static_cast<int>(h.size());
    down_.assign(h.begin(), h.end());
    up0_.clear();
    up1_.clear();
    for (int i = 0; i < len_; ++i) (i % 2 == 0 ? up0_ : up1_).push_back(static_cast<float>(2.0 * h[i]));
    upHist_.assign(channels, History());
    downHist_.assign(channels, History());
    for (auto& hs : upHist_) hs.init(static_cast<int>(up0_.size()));
    for (auto& hs : downHist_) hs.init(len_);
  }
  // one low-rate sample in, two high-rate samples out
  void up(int ch, float x, float* out2) {
    History& hs = upHist_[ch];
    hs.push(x);
    const float* d = hs.data();
    float a = 0.0f, b = 0.0f;
    for (size_t i = 0; i < up0_.size(); ++i) a += up0_[i] * d[i];
    for (size_t i = 0; i < up1_.size(); ++i) b += up1_[i] * d[i];
    out2[0] = a;
    out2[1] = b;
  }
  // two high-rate samples in, one low-rate sample out
  float down(int ch, const float* in2) {
    History& hs = downHist_[ch];
    hs.push(in2[0]);
    hs.push(in2[1]);
    const float* d = hs.data();
    float acc = 0.0f;
    for (int i = 0; i < len_; ++i) acc += down_[i] * d[i];
    return acc;
  }
  int length() const { return len_; }
  void reset() {
    for (auto& h : upHist_) h.clear();
    for (auto& h : downHist_) h.clear();
  }
 private:
  int len_ = 0;
  std::vector<float> up0_, up1_, down_;
  std::vector<History> upHist_, downHist_;
};

class Oversampler {
 public:
  // factor: 1, 2, 4 or 8. Passband kept flat to min(20 kHz, 0.4535 * fs).
  void prepare(double sampleRate, int channels, int factor) {
    channels_ = channels;
    factor_ = factor;
    stages_.clear();
    const double pass = std::min(20000.0, 0.4535 * sampleRate);
    double fsLow = sampleRate;
    for (int f = 1; f < factor; f *= 2) {
      const double fsHigh = fsLow * 2.0;
      const double transition = (fsLow - 2.0 * pass) / fsHigh;
      HalfbandStage st;
      st.init(designHalfband(transition, 110.0), channels);
      stages_.push_back(std::move(st));
      fsLow = fsHigh;
    }
    scratchA_.assign(factor, 0.0f);
    scratchB_.assign(factor, 0.0f);
  }
  int factor() const { return factor_; }
  // Source-rate latency in samples for an up() followed by down().
  double latencySamples() const {
    double lat = 0.0, scale = 1.0;
    for (const auto& st : stages_) {
      scale *= 0.5;
      lat += (st.length() - 1) * scale;  // (L-1)/2 per filter at the high rate, twice
    }
    return lat;
  }
  // x -> factor_ samples in out
  void up(int ch, float x, float* out) {
    if (factor_ == 1) { out[0] = x; return; }
    float* cur = scratchA_.data();
    float* nxt = scratchB_.data();
    cur[0] = x;
    int n = 1;
    for (auto& st : stages_) {
      for (int i = 0; i < n; ++i) st.up(ch, cur[i], nxt + 2 * i);
      std::swap(cur, nxt);
      n *= 2;
    }
    std::copy(cur, cur + n, out);
  }
  float down(int ch, const float* in) {
    if (factor_ == 1) return in[0];
    float* cur = scratchA_.data();
    float* nxt = scratchB_.data();
    std::copy(in, in + factor_, cur);
    int n = factor_;
    for (int s = static_cast<int>(stages_.size()) - 1; s >= 0; --s) {
      for (int i = 0; i < n / 2; ++i) nxt[i] = stages_[s].down(ch, cur + 2 * i);
      std::swap(cur, nxt);
      n /= 2;
    }
    return cur[0];
  }
  void reset() { for (auto& s : stages_) s.reset(); }
 private:
  int channels_ = 2, factor_ = 1;
  std::vector<HalfbandStage> stages_;
  std::vector<float> scratchA_, scratchB_;
};

}  // namespace fetdsp
