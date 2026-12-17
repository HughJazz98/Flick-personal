// Snare resonance (Astra DSP fork): a narrow EQ boost at the snare's ring
// frequency that opens only for a moment after each snare hit.
//
// Detection: a snare is the one common drum that hits the body range
// (150-350 Hz) and the wire range (2.5-8 kHz) at the same moment; kicks barely
// reach the wire range and hats don't reach the body. A hit needs both onsets
// within 15 ms. The decision then waits 25 ms to rule out a kick (its energy
// surges below 100 Hz, not in the body range) and clicks/stick ticks (a snare's
// wire buzz is still going 25 ms later; a click is long gone).
//
// Auto-tune: after each hit, the spectrum 25-145 ms after it is compared with
// the 120 ms before it, so instruments already playing cancel out. Averaged
// over hits, the snare's ring is the peak that rises every time.
#pragma once
#include <vector>
#include "psycho_bass.h"  // Biquad

namespace fetdsp {

// What to boost. The fundamental ("body", 130-300 Hz) is learned first because
// it's the most reliable peak. Ring (default) then boosts the drumhead's ring
// mode, searched at 1.5-1.85x the fundamental: a drumhead's first overtone sits
// near 1.59x, and in a dense mix it is clearer of toms, bass and low guitar.
enum class SnareRange { Body = 0, Ring = 1 };

struct SnareParams {
  float amountDb = 6.0f;    // boost at the ring frequency, 0..12
  float lengthMs = 200.0f;  // how long the boost takes to fade after a hit, 50..600
  float q = 6.0f;           // narrowness of the boost, 2..12
  bool autoTune = true;
  float manualHz = 200.0f;  // used when autoTune is off, 120..800
  float sensitivity = 0.75f; // 0..1
  SnareRange range = SnareRange::Ring;
  bool delta = false;
};

class SnareResonance {
 public:
  void prepare(double sampleRate, int channels);
  void setParams(const SnareParams& p);
  void process(float* const* channels, int frames);  // in place
  void reset();
  void resetTuning();

  float lockedHz() const { return lockedHz_; }      // 0 until found: what's being boosted (auto)
  float bodyHz() const { return bodyHz_; }          // learned fundamental, 0 until found
  float ringHz() const { return ringHz_; }          // learned ring mode, 0 until found
  float prominenceDb() const { return prominenceDb_; }  // how clearly the ring stands out
  int analysedHits() const { return analysedHits_; }
  float currentHz() const { return static_cast<float>(f0_); }
  int hitCount() const { return hits_; }
  float boostDb() const { return static_cast<float>(gainDb_); }

 private:
  static constexpr int kBins = 108;  // log-spaced 130-700 Hz
  void startAnalysis(long long hitSample);
  void stepAnalysis(int binsThisCall);
  void finishAnalysis();
  void updatePeakCoefs(double gainDb);
  void setupBins();
  void choose();

  double fs_ = 44100.0;
  int channels_ = 2;
  SnareParams p_;

  // detection
  Biquad bodyHp_, bodyLp_, wireHp_, wireLp_, kickLp_;
  double bodyFast_ = 0, bodySlow_ = 0, wireFast_ = 0, wireSlow_ = 0, kickFast_ = 0, kickSlow_ = 0;
  double cAtk_ = 0, cRelFast_ = 0, cAtkSlow_ = 0, cRelSlow_ = 0;
  long long sample_ = 0, lastBodyOnset_ = -1000000, lastWireOnset_ = -1000000, lastHit_ = -1000000;
  bool bodyAbove_ = false, wireAbove_ = false;
  bool candidate_ = false;                         // onsets paired, waiting to confirm
  long long candStart_ = 0;
  double kickBase_ = 0, bodyBase_ = 0, kickMax_ = 0, bodyMax_ = 0, wirePeak_ = 0;
  int hits_ = 0;

  // auto-tune: history of the mono signal and a spread-out Goertzel analysis
  std::vector<float> history_;
  int histPos_ = 0;
  double binHz_[kBins] = {};
  double avgDiff_[kBins] = {};
  int analysedHits_ = 0;
  bool analysisPending_ = false, analysisRunning_ = false;
  long long pendingHit_ = 0, analysisAt_ = 0;
  int nextBin_ = 0;
  double diffThisHit_[kBins] = {};
  std::vector<float> post_, pre_;  // analysis windows copied out of the history
  float lockedHz_ = 0.0f;
  float prominenceDb_ = 0.0f;
  float bodyHz_ = 0.0f, ringHz_ = 0.0f;
  double smooth_[kBins] = {};

  // boost
  Biquad peak_[2];
  double f0_ = 200.0, gainDb_ = 0.0, envelope_ = 0.0;
  int holdLeft_ = 0, coefCountdown_ = 0;
  double cGateAtk_ = 0, cGateRel_ = 0;
};

}  // namespace fetdsp
