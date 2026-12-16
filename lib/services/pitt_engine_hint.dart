/// Cross-service flag: a Flick Mod effect (FET compressor, snare resonance,
/// psychoacoustic bass, width) is on, so playback has to run on the Rust
/// engine where those effects live.
class PittEngineHint {
  PittEngineHint._();

  static bool active = false;
}
