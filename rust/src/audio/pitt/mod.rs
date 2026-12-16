//! Flick Mod: PittPlayer-style effects, ported from the Astra DSP fork's C++
//! (native/fet-compressor). Same maths, same float/double precision per step,
//! so both players sound the same.
//!
//! Chain (PittPlayer order): psychoacoustic bass (before Flick's EQ), then after
//! Flick's dynamics: FET compressor (oversampled) -> snare resonance -> stereo
//! width -> sound protection, then Flick's volume.
//!
//! Every effect processes interleaved stereo (or mono) in place, allocates
//! nothing after `new`, and is a no-op for more than two channels.

pub mod biquad;
pub mod chain;
pub mod fet;
pub mod limiter;
pub mod oversampler;
pub mod psycho_bass;
pub mod snare;
pub mod width;

pub use chain::{PittChain, PittMeters, PittSettings};

#[cfg(test)]
mod tests;

/// The settings the app last chose. Every engine reads these when it is built,
/// so they survive Flick recreating the engine (sample-rate changes, USB DAC
/// reconnects) the same way its EQ has to.
static CURRENT: parking_lot::Mutex<Option<PittSettings>> = parking_lot::const_mutex(None);

pub fn current_settings() -> PittSettings {
    CURRENT.lock().unwrap_or_default()
}

pub fn store_settings(s: PittSettings) {
    *CURRENT.lock() = Some(s);
}

/// Meter readouts written by the audio thread, read by the UI (lock-free).
#[derive(Default)]
pub struct PittMeterCells {
    fet_gr: std::sync::atomic::AtomicU32,
    fet_makeup: std::sync::atomic::AtomicU32,
    snare_boost: std::sync::atomic::AtomicU32,
    snare_locked: std::sync::atomic::AtomicU32,
    snare_body: std::sync::atomic::AtomicU32,
    snare_ring: std::sync::atomic::AtomicU32,
    snare_hits: std::sync::atomic::AtomicU32,
    protection_gr: std::sync::atomic::AtomicU32,
}

impl PittMeterCells {
    pub fn store(&self, m: &PittMeters) {
        use std::sync::atomic::Ordering::Relaxed;
        self.fet_gr.store(m.fet_gain_reduction_db.to_bits(), Relaxed);
        self.fet_makeup.store(m.fet_makeup_db.to_bits(), Relaxed);
        self.snare_boost.store(m.snare_boost_db.to_bits(), Relaxed);
        self.snare_locked.store(m.snare_locked_hz.to_bits(), Relaxed);
        self.snare_body.store(m.snare_body_hz.to_bits(), Relaxed);
        self.snare_ring.store(m.snare_ring_hz.to_bits(), Relaxed);
        self.snare_hits.store(m.snare_hits, Relaxed);
        self.protection_gr.store(m.protection_gain_reduction_db.to_bits(), Relaxed);
    }
    pub fn load(&self) -> PittMeters {
        use std::sync::atomic::Ordering::Relaxed;
        let f = |a: &std::sync::atomic::AtomicU32| f32::from_bits(a.load(Relaxed));
        PittMeters {
            fet_gain_reduction_db: f(&self.fet_gr),
            fet_makeup_db: f(&self.fet_makeup),
            snare_boost_db: f(&self.snare_boost),
            snare_locked_hz: f(&self.snare_locked),
            snare_body_hz: f(&self.snare_body),
            snare_ring_hz: f(&self.snare_ring),
            snare_hits: self.snare_hits.load(Relaxed),
            protection_gain_reduction_db: f(&self.protection_gr),
        }
    }
}

/// Mailbox from the command side to the audio thread. Rebuilt chains are
/// swapped in by the audio thread and the old one handed back here, so the
/// audio thread never allocates or frees.
#[derive(Default)]
pub struct PittMailbox {
    pub settings: Option<PittSettings>,
    pub chain: Option<Box<PittChain>>,
    pub reset_tuning: bool,
    pub retired: Option<Box<PittChain>>,
}
