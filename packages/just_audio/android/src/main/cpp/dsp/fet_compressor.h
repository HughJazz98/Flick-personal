// FET compressor modelled on the 1176 behaviour PittPlayer describes:
// feedback detection, ratio buttons that also move threshold and knee,
// 20-800 us attack, 50-1100 ms two-stage release, light JFET colour that
// grows with gain reduction. Runs inside an oversampler (default 8x).
#pragma once
#include <vector>
#include "oversampler.h"

namespace fetdsp {

enum class FetRatio { R4, R8, R12, R20, All };

struct FetParams {
  float inputDb = 0.0f;     // drive into the fixed threshold
  float outputDb = 0.0f;    // trim after compression
  float attackUs = 250.0f;  // 20..800
  float releaseMs = 300.0f; // 50..1100
  FetRatio ratio = FetRatio::R4;
  bool autoMakeup = true;   // keep 0 dBFS peaks where they were
  bool delta = false;       // output only what the compressor removes
  float colour = 1.0f;      // 0 = clean, 1 = default JFET colour
};

class FetCompressor {
 public:
  void prepare(double sampleRate, int channels, int oversampleFactor);
  void setParams(const FetParams& p);
  // In-place, planar channels.
  void process(float* const* channels, int frames);
  void reset();

  float gainReductionDb() const { return grOut_; }  // for a meter
  float thresholdDb() const { return thresholdDb_; }
  float makeupDb() const { return makeupDb_; }
  double latencySamples() const { return os_.latencySamples(); }

 private:
  float staticGr(float levelDb) const;  // target gain reduction (dB) for a detector level
  void updateCoefficients();
  float solveMakeup() const;

  double fs_ = 44100.0, fsOs_ = 352800.0;
  int channels_ = 2, factor_ = 8;
  FetParams p_;
  Oversampler os_;

  // derived
  float thresholdDb_ = -18.0f, kneeDb_ = 6.0f, slope_ = 3.0f;  // slope = ratio - 1 (feedback)
  float colourAmount_ = 1.0f;
  float aAtt_ = 0, aRel_ = 0, aCharge_ = 0, aSlowRel_ = 0;
  float inGain_ = 1, outGain_ = 1, makeupDb_ = 0;

  // state
  float grFast_ = 0, grSlow_ = 0, grOut_ = 0;
  std::vector<float> prevCore_;  // feedback taps (previous output, pre-makeup)
  std::vector<float> dcX_, dcY_;
  float dcCoef_ = 0.9995f;
  std::vector<std::vector<float>> osBuf_;
};

}  // namespace fetdsp
