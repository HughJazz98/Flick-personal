//! Flick Mod: PittPlayer-style effects (psychoacoustic bass, FET compressor
//! with 8x oversampling, snare resonance, stereo width, sound protection).
use crate::api::audio_api::read_audio_engine;
use crate::audio::pitt::{self, PittMeters, PittSettings};

/// All effect settings, sent from Dart as one object.
#[derive(Clone, Copy, Debug)]
pub struct PittEffectsConfig {
    pub bass_enabled: bool,
    pub bass_cutoff_hz: f32,
    pub bass_amount: f32,
    pub bass_delta: bool,
    pub fet_enabled: bool,
    pub fet_input_db: f32,
    pub fet_output_db: f32,
    pub fet_attack_us: f32,
    pub fet_release_ms: f32,
    /// 0 = 4:1, 1 = 8:1, 2 = 12:1, 3 = 20:1, 4 = All buttons
    pub fet_ratio: i32,
    /// 1, 2, 4 or 8
    pub fet_oversample: u32,
    pub fet_delta: bool,
    pub snare_enabled: bool,
    pub snare_amount_db: f32,
    pub snare_length_ms: f32,
    pub snare_q: f32,
    pub snare_auto_tune: bool,
    pub snare_manual_hz: f32,
    pub snare_sensitivity: f32,
    pub snare_target_ring: bool,
    pub snare_delta: bool,
    pub width_enabled: bool,
    pub width_percent: f32,
    pub width_delta: bool,
    pub protection_enabled: bool,
    pub protection_ceiling_db: f32,
}

/// Meter readouts for the effects screen.
#[derive(Clone, Copy, Debug)]
pub struct PittEffectsMeters {
    pub fet_gain_reduction_db: f32,
    pub fet_makeup_db: f32,
    pub snare_boost_db: f32,
    pub snare_locked_hz: f32,
    pub snare_body_hz: f32,
    pub snare_ring_hz: f32,
    pub snare_hits: u32,
    pub protection_gain_reduction_db: f32,
}

impl From<PittEffectsConfig> for PittSettings {
    fn from(c: PittEffectsConfig) -> Self {
        let os = match c.fet_oversample {
            0..=1 => 1,
            2 => 2,
            3..=4 => 4,
            _ => 8,
        };
        PittSettings {
            bass_enabled: c.bass_enabled,
            bass_cutoff_hz: c.bass_cutoff_hz.clamp(40.0, 200.0),
            bass_amount: c.bass_amount.clamp(0.0, 1.0),
            bass_delta: c.bass_delta,
            fet_enabled: c.fet_enabled,
            fet_input_db: c.fet_input_db.clamp(-24.0, 36.0),
            fet_output_db: c.fet_output_db.clamp(-24.0, 24.0),
            fet_attack_us: c.fet_attack_us.clamp(20.0, 800.0),
            fet_release_ms: c.fet_release_ms.clamp(50.0, 1100.0),
            fet_ratio: c.fet_ratio.clamp(0, 4),
            fet_oversample: os,
            fet_delta: c.fet_delta,
            snare_enabled: c.snare_enabled,
            snare_amount_db: c.snare_amount_db.clamp(0.0, 18.0),
            snare_length_ms: c.snare_length_ms.clamp(30.0, 600.0),
            snare_q: c.snare_q.clamp(0.5, 20.0),
            snare_auto_tune: c.snare_auto_tune,
            snare_manual_hz: c.snare_manual_hz.clamp(100.0, 1200.0),
            snare_sensitivity: c.snare_sensitivity.clamp(0.0, 1.0),
            snare_target_ring: c.snare_target_ring,
            snare_delta: c.snare_delta,
            width_enabled: c.width_enabled,
            width_percent: c.width_percent.clamp(0.0, 200.0),
            width_delta: c.width_delta,
            protection_enabled: c.protection_enabled,
            protection_ceiling_db: c.protection_ceiling_db.clamp(-12.0, 0.0),
        }
    }
}

impl From<PittSettings> for PittEffectsConfig {
    fn from(s: PittSettings) -> Self {
        PittEffectsConfig {
            bass_enabled: s.bass_enabled,
            bass_cutoff_hz: s.bass_cutoff_hz,
            bass_amount: s.bass_amount,
            bass_delta: s.bass_delta,
            fet_enabled: s.fet_enabled,
            fet_input_db: s.fet_input_db,
            fet_output_db: s.fet_output_db,
            fet_attack_us: s.fet_attack_us,
            fet_release_ms: s.fet_release_ms,
            fet_ratio: s.fet_ratio,
            fet_oversample: s.fet_oversample,
            fet_delta: s.fet_delta,
            snare_enabled: s.snare_enabled,
            snare_amount_db: s.snare_amount_db,
            snare_length_ms: s.snare_length_ms,
            snare_q: s.snare_q,
            snare_auto_tune: s.snare_auto_tune,
            snare_manual_hz: s.snare_manual_hz,
            snare_sensitivity: s.snare_sensitivity,
            snare_target_ring: s.snare_target_ring,
            snare_delta: s.snare_delta,
            width_enabled: s.width_enabled,
            width_percent: s.width_percent,
            width_delta: s.width_delta,
            protection_enabled: s.protection_enabled,
            protection_ceiling_db: s.protection_ceiling_db,
        }
    }
}

impl From<PittMeters> for PittEffectsMeters {
    fn from(m: PittMeters) -> Self {
        PittEffectsMeters {
            fet_gain_reduction_db: m.fet_gain_reduction_db,
            fet_makeup_db: m.fet_makeup_db,
            snare_boost_db: m.snare_boost_db,
            snare_locked_hz: m.snare_locked_hz,
            snare_body_hz: m.snare_body_hz,
            snare_ring_hz: m.snare_ring_hz,
            snare_hits: m.snare_hits,
            protection_gain_reduction_db: m.protection_gain_reduction_db,
        }
    }
}

/// Factory defaults (everything off except Sound Protection).
#[flutter_rust_bridge::frb(sync)]
pub fn pitt_default_config() -> PittEffectsConfig {
    PittSettings::default().into()
}

/// Apply settings now and remember them for every engine Flick creates later.
/// Returns true when at least one audible effect is on (the app then routes
/// playback to the Rust engine so the effects actually run).
#[flutter_rust_bridge::frb(sync)]
pub fn pitt_set_effects(config: PittEffectsConfig) -> bool {
    let settings: PittSettings = config.into();
    pitt::store_settings(settings);
    let _ = read_audio_engine(|handle| handle.set_pitt_effects(settings));
    settings.any_effect_enabled()
}

/// Forget the learned snare frequency (call on track change).
#[flutter_rust_bridge::frb(sync)]
pub fn pitt_reset_snare_tuning() {
    let _ = read_audio_engine(|handle| handle.reset_pitt_snare_tuning());
}

/// Latest meters; all zero when no engine is running.
#[flutter_rust_bridge::frb(sync)]
pub fn pitt_get_meters() -> PittEffectsMeters {
    read_audio_engine(|handle| handle.pitt_meters())
        .unwrap_or_default()
        .into()
}
