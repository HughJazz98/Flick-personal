//! The Flick Mod effect chain. `process_pre` runs before Flick's EQ (bass);
//! `process_post` runs after Flick's dynamics and before volume (compressor,
//! snare resonance, width, sound protection).
use super::fet::{FetCompressor, FetParams, FetRatio};
use super::limiter::{Limiter, LimiterParams};
use super::psycho_bass::{BassParams, PsychoBass};
use super::snare::{SnareParams, SnareResonance, SnareTarget};
use super::width::StereoWidth;

/// Every user-facing setting, flat so it crosses the Dart bridge as one struct.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PittSettings {
    // psychoacoustic bass
    pub bass_enabled: bool,
    pub bass_cutoff_hz: f32, // 60 | 80 | 120
    pub bass_amount: f32,    // 0..1
    pub bass_delta: bool,
    // FET compressor
    pub fet_enabled: bool,
    pub fet_input_db: f32,
    pub fet_output_db: f32,
    pub fet_attack_us: f32,
    pub fet_release_ms: f32,
    pub fet_ratio: i32, // 0=4, 1=8, 2=12, 3=20, 4=All
    pub fet_oversample: u32, // 1 | 2 | 4 | 8
    pub fet_delta: bool,
    // snare resonance
    pub snare_enabled: bool,
    pub snare_amount_db: f32,
    pub snare_length_ms: f32,
    pub snare_q: f32,
    pub snare_auto_tune: bool,
    pub snare_manual_hz: f32,
    pub snare_sensitivity: f32, // 0..1
    pub snare_target_ring: bool,
    pub snare_delta: bool,
    // stereo width
    pub width_enabled: bool,
    pub width_percent: f32,
    pub width_delta: bool,
    // sound protection
    pub protection_enabled: bool,
    pub protection_ceiling_db: f32,
}

impl Default for PittSettings {
    fn default() -> Self {
        Self {
            bass_enabled: false,
            bass_cutoff_hz: 80.0,
            bass_amount: 0.5,
            bass_delta: false,
            fet_enabled: false,
            fet_input_db: 0.0,
            fet_output_db: 0.0,
            fet_attack_us: 250.0,
            fet_release_ms: 300.0,
            fet_ratio: 0,
            fet_oversample: 8,
            fet_delta: false,
            snare_enabled: false,
            snare_amount_db: 6.0,
            snare_length_ms: 200.0,
            snare_q: 6.0,
            snare_auto_tune: true,
            snare_manual_hz: 200.0,
            snare_sensitivity: 0.75,
            snare_target_ring: true,
            snare_delta: false,
            width_enabled: false,
            width_percent: 125.0,
            width_delta: false,
            protection_enabled: true,
            protection_ceiling_db: -1.0,
        }
    }
}

impl PittSettings {
    /// True when any stage changes the sound (Sound Protection alone only
    /// catches overs, so it doesn't count as "on").
    pub fn any_effect_enabled(&self) -> bool {
        self.bass_enabled
            || self.fet_enabled
            || self.snare_enabled
            || (self.width_enabled && (self.width_percent != 100.0 || self.width_delta))
    }
}

/// Readouts for the UI meters.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PittMeters {
    pub fet_gain_reduction_db: f32,
    pub fet_makeup_db: f32,
    pub snare_boost_db: f32,
    pub snare_locked_hz: f32,
    pub snare_body_hz: f32,
    pub snare_ring_hz: f32,
    pub snare_hits: u32,
    pub protection_gain_reduction_db: f32,
}

pub struct PittChain {
    sample_rate: f64,
    channels: usize,
    settings: PittSettings,
    bass: PsychoBass,
    fet: FetCompressor,
    snare: SnareResonance,
    width: StereoWidth,
    limiter: Limiter,
}

impl PittChain {
    pub fn new(sample_rate: u32, channels: usize, settings: PittSettings) -> Self {
        let fs = sample_rate.max(8000) as f64;
        let mut chain = Self {
            sample_rate: fs,
            channels,
            settings,
            bass: PsychoBass::new(fs),
            fet: FetCompressor::new(fs, channels.clamp(1, 2), settings.fet_oversample as usize),
            snare: SnareResonance::new(fs),
            width: StereoWidth::new(),
            limiter: Limiter::new(fs),
        };
        chain.apply(settings);
        chain
    }

    pub fn sample_rate(&self) -> u32 {
        self.sample_rate as u32
    }
    pub fn channels(&self) -> usize {
        self.channels
    }
    pub fn settings(&self) -> PittSettings {
        self.settings
    }

    /// True when the oversampling factor changed, which needs a rebuilt
    /// compressor (allocates; call `new` off the audio thread).
    pub fn needs_rebuild_for(&self, s: &PittSettings) -> bool {
        s.fet_oversample as usize != self.fet.oversample()
    }

    /// Apply settings without allocating.
    pub fn apply(&mut self, s: PittSettings) {
        let was = self.settings;
        self.settings = s;
        self.bass.set_params(BassParams { cutoff_hz: s.bass_cutoff_hz, amount: s.bass_amount, delta: s.bass_delta });
        self.fet.set_params(FetParams {
            input_db: s.fet_input_db,
            output_db: s.fet_output_db,
            attack_us: s.fet_attack_us,
            release_ms: s.fet_release_ms,
            ratio: FetRatio::from_code(s.fet_ratio),
            auto_makeup: true,
            delta: s.fet_delta,
            colour: 1.0,
        });
        self.snare.set_params(SnareParams {
            amount_db: s.snare_amount_db,
            length_ms: s.snare_length_ms,
            q: s.snare_q,
            auto_tune: s.snare_auto_tune,
            manual_hz: s.snare_manual_hz,
            sensitivity: s.snare_sensitivity,
            target: if s.snare_target_ring { SnareTarget::Ring } else { SnareTarget::Body },
            delta: s.snare_delta,
        });
        self.width.set(if s.width_enabled { s.width_percent } else { 100.0 }, s.width_enabled && s.width_delta);
        self.limiter.set_params(LimiterParams { ceiling_db: s.protection_ceiling_db, release_ms: 80.0 });
        // a stage that was off holds stale state; start it clean
        if s.bass_enabled && !was.bass_enabled {
            self.bass.reset();
        }
        if s.fet_enabled && !was.fet_enabled {
            self.fet.reset();
        }
        if s.snare_enabled && !was.snare_enabled {
            self.snare.reset();
        }
        if s.protection_enabled && !was.protection_enabled {
            self.limiter.reset();
        }
    }

    /// New track: forget the learned snare frequency.
    pub fn reset_snare_tuning(&mut self) {
        self.snare.reset_tuning();
    }

    pub fn has_pre(&self) -> bool {
        self.settings.bass_enabled
    }
    pub fn has_post(&self) -> bool {
        let s = &self.settings;
        s.fet_enabled || s.snare_enabled || !self.width.is_identity() || s.protection_enabled
    }

    /// Before Flick's EQ: psychoacoustic bass.
    pub fn process_pre(&mut self, buf: &mut [f32], channels: usize) {
        if channels != self.channels || channels == 0 || channels > 2 {
            return;
        }
        if self.settings.bass_enabled {
            self.bass.process(buf, channels);
        }
    }

    /// After Flick's dynamics, before volume.
    pub fn process_post(&mut self, buf: &mut [f32], channels: usize) {
        if channels != self.channels || channels == 0 || channels > 2 {
            return;
        }
        if self.settings.fet_enabled {
            self.fet.process(buf, channels);
        }
        if self.settings.snare_enabled {
            self.snare.process(buf, channels);
        }
        self.width.process(buf, channels);
        if self.settings.protection_enabled {
            self.limiter.process(buf, channels);
        }
    }

    pub fn meters(&self) -> PittMeters {
        PittMeters {
            fet_gain_reduction_db: if self.settings.fet_enabled { self.fet.gain_reduction_db() } else { 0.0 },
            fet_makeup_db: self.fet.makeup_db(),
            snare_boost_db: if self.settings.snare_enabled { self.snare.boost_db() } else { 0.0 },
            snare_locked_hz: self.snare.locked_hz(),
            snare_body_hz: self.snare.body_hz(),
            snare_ring_hz: self.snare.ring_hz(),
            snare_hits: self.snare.hit_count(),
            protection_gain_reduction_db: if self.settings.protection_enabled { self.limiter.gain_reduction_db() } else { 0.0 },
        }
    }
}
