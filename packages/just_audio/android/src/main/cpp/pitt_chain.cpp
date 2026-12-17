#include "pitt_chain.h"

#include <algorithm>
#include <cmath>
#include <cstring>

namespace flickmod {

static float clampf(float v, float lo, float hi) {
  if (!(v == v)) return lo;
  return std::min(hi, std::max(lo, v));
}

Settings Settings::fromArray(const float* p, int n) {
  Settings s;
  if (n < kParamCount) return s;
  auto on = [&](int i) { return p[i] > 0.5f; };
  s.bassOn = on(kBassOn);
  s.bassCutoff = clampf(p[kBassCutoff], 40, 200);
  s.bassAmount = clampf(p[kBassAmount], 0, 1);
  s.bassDelta = on(kBassDelta);
  s.fetOn = on(kFetOn);
  s.fetInput = clampf(p[kFetInput], -24, 36);
  s.fetOutput = clampf(p[kFetOutput], -24, 24);
  s.fetAttack = clampf(p[kFetAttack], 20, 800);
  s.fetRelease = clampf(p[kFetRelease], 50, 1100);
  s.fetRatio = static_cast<int>(clampf(p[kFetRatio], 0, 4) + 0.5f);
  const int os = static_cast<int>(p[kFetOversample] + 0.5f);
  s.fetOversample = os <= 1 ? 1 : os == 2 ? 2 : os <= 4 ? 4 : 8;
  s.fetDelta = on(kFetDelta);
  s.snareOn = on(kSnareOn);
  s.snareAmount = clampf(p[kSnareAmount], 0, 18);
  s.snareLength = clampf(p[kSnareLength], 30, 600);
  s.snareQ = clampf(p[kSnareQ], 0.5f, 20);
  s.snareAuto = on(kSnareAuto);
  s.snareManual = clampf(p[kSnareManual], 100, 1200);
  s.snareSensitivity = clampf(p[kSnareSensitivity], 0, 1);
  s.snareRing = on(kSnareRing);
  s.snareDelta = on(kSnareDelta);
  s.widthOn = on(kWidthOn);
  s.widthPercent = clampf(p[kWidthPercent], 0, 200);
  s.widthDelta = on(kWidthDelta);
  s.protectOn = on(kProtectOn);
  s.protectCeiling = clampf(p[kProtectCeiling], -12, 0);
  return s;
}

void Chain::prepare(double sampleRate, int channels) {
  fs_ = sampleRate > 8000 ? sampleRate : 48000;
  ch_ = channels == 1 ? 1 : 2;
  fetOversample_ = s_.fetOversample;
  bass_.prepare(fs_, ch_);
  fet_.prepare(fs_, ch_, fetOversample_);
  snare_.prepare(fs_, ch_);
  limiter_.prepare(fs_, ch_);
  for (auto& v : planar_) v.assign(kBlock, 0.0f);
  backup_.assign(static_cast<size_t>(kBlock) * ch_, 0.0f);
  prepared_ = true;
  const Settings s = s_;
  s_ = Settings();  // force every stage to take the settings below
  apply(s);
}

void Chain::apply(const Settings& s) {
  const Settings was = s_;
  s_ = s;
  if (!prepared_) return;
  if (s.fetOversample != fetOversample_) {
    fetOversample_ = s.fetOversample;
    fet_.prepare(fs_, ch_, fetOversample_);
  }
  PsychoBassParams bp;
  bp.cutoffHz = s.bassCutoff;
  bp.amount = s.bassAmount;
  bp.delta = s.bassDelta;
  bass_.setParams(bp);

  FetParams fp;
  fp.inputDb = s.fetInput;
  fp.outputDb = s.fetOutput;
  fp.attackUs = s.fetAttack;
  fp.releaseMs = s.fetRelease;
  fp.ratio = static_cast<FetRatio>(s.fetRatio);
  fp.autoMakeup = true;
  fp.delta = s.fetDelta;
  fp.colour = 1.0f;
  fet_.setParams(fp);

  SnareParams sp;
  sp.amountDb = s.snareAmount;
  sp.lengthMs = s.snareLength;
  sp.q = s.snareQ;
  sp.autoTune = s.snareAuto;
  sp.manualHz = s.snareManual;
  sp.sensitivity = s.snareSensitivity;
  sp.range = s.snareRing ? SnareRange::Ring : SnareRange::Body;
  sp.delta = s.snareDelta;
  snare_.setParams(sp);

  LimiterParams lp;
  lp.ceilingDb = s.protectCeiling;
  lp.releaseMs = 80.0f;
  limiter_.setParams(lp);

  // A stage that was off holds stale state; start it clean.
  if (s.bassOn && !was.bassOn) bass_.reset();
  if (s.fetOn && !was.fetOn) fet_.reset();
  if (s.snareOn && !was.snareOn) snare_.reset();
  if (s.anyOn() && !was.anyOn()) limiter_.reset();
}

void Chain::reset() {
  bass_.reset();
  fet_.reset();
  snare_.reset();
  limiter_.reset();
}

void Chain::resetTuning() { snare_.resetTuning(); }

void Chain::width(int frames) {
  if (ch_ != 2 || !s_.widthActive()) return;
  const float w = s_.widthPercent / 100.0f;
  const float same = s_.widthDelta ? (w - 1.0f) / 2.0f : (1.0f + w) / 2.0f;
  const float cross = (1.0f - w) / 2.0f;
  float* l = planar_[0].data();
  float* r = planar_[1].data();
  for (int i = 0; i < frames; ++i) {
    const float a = l[i], b = r[i];
    l[i] = same * a + cross * b;
    r[i] = cross * a + same * b;
  }
}

bool Chain::process(float* io, int frames) {
  if (!prepared_ || !s_.anyOn()) return true;
  bool ok = true;
  for (int done = 0; done < frames; done += kBlock) {
    const int n = std::min(kBlock, frames - done);
    float* block = io + static_cast<size_t>(done) * ch_;
    std::memcpy(backup_.data(), block, sizeof(float) * n * ch_);
    for (int i = 0; i < n; ++i)
      for (int c = 0; c < ch_; ++c) planar_[c][i] = block[i * ch_ + c];
    float* chans[2] = {planar_[0].data(), planar_[ch_ == 2 ? 1 : 0].data()};
    if (s_.bassOn) bass_.process(chans, n);
    if (s_.fetOn) fet_.process(chans, n);
    if (s_.snareOn) snare_.process(chans, n);
    width(n);
    if (s_.protectOn) limiter_.process(chans, n);
    bool finite = true;
    for (int i = 0; i < n && finite; ++i)
      for (int c = 0; c < ch_; ++c)
        if (!std::isfinite(planar_[c][i])) { finite = false; break; }
    if (!finite) {
      // Never let a bad state reach the speakers: drop it and pass through.
      std::memcpy(block, backup_.data(), sizeof(float) * n * ch_);
      reset();
      ok = false;
      continue;
    }
    for (int i = 0; i < n; ++i)
      for (int c = 0; c < ch_; ++c) block[i * ch_ + c] = planar_[c][i];
  }
  return ok;
}

Meters Chain::meters() const {
  Meters m;
  m.fetGr = s_.fetOn ? fet_.gainReductionDb() : 0.0f;
  m.fetMakeup = fet_.makeupDb();
  m.snareBoost = s_.snareOn ? snare_.boostDb() : 0.0f;
  m.snareLocked = snare_.lockedHz();
  m.snareBody = snare_.bodyHz();
  m.snareRing = snare_.ringHz();
  m.snareHits = static_cast<float>(snare_.hitCount());
  m.protectGr = s_.protectOn && s_.anyOn() ? limiter_.gainReductionDb() : 0.0f;
  return m;
}

}  // namespace flickmod
