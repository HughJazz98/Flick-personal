// Psychoacoustic bass, modelled on PittPlayer's: generates the 2nd, 3rd and 4th
// harmonics of the deep bass and adds them on top of the original, so the ear
// fills in the missing fundamental on earbuds and small speakers.
//
// Each harmonic is built from the bass's own instantaneous phase and amplitude
// (analytic signal from a 90-degree allpass pair): harmonic k = A*cos(k*phase).
// So the added layers follow the pitch and shape of what's playing, stay in the
// same balance for quiet and loud notes, and carry no envelope-driven offset
// (the earlier envelope/Chebyshev version turned every attack into a thump).
#pragma once
#include <vector>

namespace fetdsp {

struct Biquad {
  double b0 = 1, b1 = 0, b2 = 0, a1 = 0, a2 = 0;
  double z1 = 0, z2 = 0;
  void lowpass(double fs, double f, double q);
  void highpass(double fs, double f, double q);
  void reset() { z1 = z2 = 0; }
  inline double run(double x) {
    const double y = b0 * x + z1;
    z1 = b1 * x - a1 * y + z2;
    z2 = b2 * x - a2 * y;
    return y;
  }
};

struct PsychoBassParams {
  float cutoffHz = 80.0f;  // "Works below": 60, 80 or 120
  float amount = 0.5f;     // 0..1
  bool delta = false;      // output only the added harmonics
};

// 90-degree phase-difference allpass pair (Olli Niemitalo's coefficients),
// accurate to about 1 degree from 20 Hz up at 44.1/48 kHz.
class HilbertPair {
 public:
  void reset();
  void run(double x, double& inPhase, double& quadrature);
 private:
  double x1_[4][2] = {}, y1_[4][2] = {}, x2_[4][2] = {}, y2_[4][2] = {};
  double delayed_ = 0.0;
};

class PsychoBass {
 public:
  void prepare(double sampleRate, int channels);
  void setParams(const PsychoBassParams& p);
  void process(float* const* channels, int frames);  // in place
  void reset();

 private:
  void design();
  double fs_ = 44100.0;
  int channels_ = 2;
  PsychoBassParams p_;
  Biquad lp_[2];       // 4th-order Butterworth: isolate the deep bass (mono sum)
  Biquad hp_[2];       // 4th-order Butterworth at the cutoff: keep only what's above it
  Biquad top_;         // gentle 2nd-order lowpass on the harmonics
  HilbertPair hilbert_;
  int decimation_ = 1;   // the phase network runs at <= ~48 kHz (it is designed for that range)
  int phaseCounter_ = 0;
  double held_ = 0.0;
};

}  // namespace fetdsp
