// Flick Mod: PittPlayer-lite effect chain for Media3 (no Rust in the path).
// Order: psychoacoustic bass -> FET compressor (oversampled) -> snare
// resonance -> stereo width -> sound protection. Interleaved float in place.
#pragma once
#include <atomic>
#include <vector>

#include "dsp/fet_compressor.h"
#include "dsp/limiter.h"
#include "dsp/psycho_bass.h"
#include "dsp/snare_resonance.h"

namespace flickmod {

using namespace fetdsp;

// Index layout of the float[] the Java side sends (keep in sync with
// PittEffects.java).
enum Param {
  kBassOn, kBassCutoff, kBassAmount, kBassDelta,
  kFetOn, kFetInput, kFetOutput, kFetAttack, kFetRelease, kFetRatio, kFetOversample, kFetDelta,
  kSnareOn, kSnareAmount, kSnareLength, kSnareQ, kSnareAuto, kSnareManual, kSnareSensitivity,
  kSnareRing, kSnareDelta,
  kWidthOn, kWidthPercent, kWidthDelta,
  kProtectOn, kProtectCeiling,
  kParamCount
};

struct Settings {
  bool bassOn = false, bassDelta = false;
  float bassCutoff = 80, bassAmount = 0.5f;
  bool fetOn = false, fetDelta = false;
  float fetInput = 0, fetOutput = 0, fetAttack = 250, fetRelease = 300;
  int fetRatio = 0, fetOversample = 8;
  bool snareOn = false, snareAuto = true, snareRing = true, snareDelta = false;
  float snareAmount = 6, snareLength = 200, snareQ = 6, snareManual = 200, snareSensitivity = 0.75f;
  bool widthOn = false, widthDelta = false;
  float widthPercent = 125;
  bool protectOn = true;
  float protectCeiling = -1;

  static Settings fromArray(const float* p, int n);
  bool widthActive() const { return widthOn && (widthPercent != 100.0f || widthDelta); }
  bool anyOn() const { return bassOn || fetOn || snareOn || widthActive(); }
};

struct Meters {
  float fetGr = 0, fetMakeup = 0, snareBoost = 0, snareLocked = 0, snareBody = 0, snareRing = 0;
  float snareHits = 0, protectGr = 0;
};

class Chain {
 public:
  void prepare(double sampleRate, int channels);
  void apply(const Settings& s);
  void reset();        // seek / discontinuity: clear filter state, keep snare tuning
  void resetTuning();  // new song
  // Returns false (and leaves `io` as it came in) if the output went bad.
  bool process(float* io, int frames);
  Meters meters() const;
  const Settings& settings() const { return s_; }

 private:
  static constexpr int kBlock = 1024;
  void width(int frames);

  double fs_ = 48000;
  int ch_ = 2;
  Settings s_;
  bool prepared_ = false;
  PsychoBass bass_;
  FetCompressor fet_;
  int fetOversample_ = 8;
  SnareResonance snare_;
  Limiter limiter_;
  std::vector<float> planar_[2];
  std::vector<float> backup_;
};

}  // namespace flickmod
