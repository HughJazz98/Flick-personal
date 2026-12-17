// Sound Protection: stereo-linked lookahead peak limiter (last stage, like
// PittPlayer's "Ceiling Protection"). Nothing leaves the chain above the
// ceiling; below it the audio is only delayed (gain stays exactly 1.0).
//
// Gain computer: the gain each sample needs, held as a minimum over the
// lookahead window, released exponentially, then smoothed by a moving average
// of the same length. That ramps the gain down across the lookahead so it has
// reached the needed value by the time the peak leaves the delay line.
#pragma once
#include <vector>

namespace fetdsp {

struct LimiterParams {
  float ceilingDb = -1.0f;   // -1 dBFS leaves margin for inter-sample peaks in the DAC
  float releaseMs = 80.0f;
};

class Limiter {
 public:
  void prepare(double sampleRate, int channels);
  void setParams(const LimiterParams& p);
  void process(float* const* channels, int frames);  // in place
  void reset();
  int latencySamples() const { return lookahead_ - 1; }
  float gainReductionDb() const { return grDb_; }

 private:
  double fs_ = 44100.0;
  int channels_ = 2;
  int lookahead_ = 66;
  LimiterParams p_;
  float ceiling_ = 0.891f;
  double releaseCoef_ = 0.0;

  std::vector<std::vector<float>> delay_;  // per channel, lookahead_ samples
  std::vector<double> need_;               // ring of needed gains (window minimum)
  std::vector<double> held_;               // ring of released gains (box average)
  int pos_ = 0;
  double released_ = 1.0;
  double boxSum_ = 0.0;
  int boxRefresh_ = 0;
  float grDb_ = 0.0f;
};

}  // namespace fetdsp
