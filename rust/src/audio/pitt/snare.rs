//! Snare resonance: a narrow EQ boost at the snare's ring frequency, opened for
//! a moment after each snare hit.
//!
//! Detection: body (150-350 Hz) and wire (2.5-8 kHz) onsets within 15 ms,
//! confirmed 25 ms later (the body rose more than the sub-kick band, and the
//! wire buzz is still going). Tuning, learned per track from isolated hits:
//! spectrum 25-145 ms after the hit minus the 120 ms before it, averaged. The
//! fundamental (130-300 Hz) locks first; Ring mode then boosts the strongest
//! peak at 1.5-1.85x it (a drumhead's first overtone sits near 1.59x).
use super::biquad::Biquad;
use std::f64::consts::PI;

const FLOOR: f64 = 1e-7;
const PAIR_WINDOW: f64 = 0.015;
const REFRACTORY: f64 = 0.06;
const CONFIRM: f64 = 0.025;
const WIRE_SUSTAIN: f64 = 0.45;
const HOLD: f64 = 0.060;
const HISTORY: f64 = 0.40;
const POST_START: f64 = 0.025;
const POST_END: f64 = 0.145;
const PRE_START: f64 = -0.130;
const PRE_END: f64 = -0.010;
const LOCK_HITS: u32 = 12;
const LOCK_PROMINENCE_DB: f64 = 3.0;
const BINS: usize = 108;

#[inline]
fn coef(seconds: f64, fs: f64) -> f64 {
    1.0 - (-1.0 / (seconds * fs)).exp()
}
#[inline]
fn db(v: f64) -> f64 {
    20.0 * v.max(FLOOR).log10()
}

fn goertzel_power(x: &[f32], f: f64, fs: f64) -> f64 {
    let n = x.len();
    let w = 2.0 * PI * f / fs;
    let c = 2.0 * w.cos();
    let (mut s1, mut s2) = (0.0f64, 0.0f64);
    for (i, &v) in x.iter().enumerate() {
        let hann = 0.5 - 0.5 * (2.0 * PI * i as f64 / (n - 1) as f64).cos();
        let s = v as f64 * hann + c * s1 - s2;
        s2 = s1;
        s1 = s;
    }
    s1 * s1 + s2 * s2 - c * s1 * s2
}

/// k-th smallest (same element std::nth_element selects).
fn nth(values: &mut [f64], k: usize) -> f64 {
    *values.select_nth_unstable_by(k, |a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal)).1
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SnareTarget {
    Body,
    Ring,
}

#[derive(Clone, Copy, Debug)]
pub struct SnareParams {
    pub amount_db: f32,
    pub length_ms: f32,
    pub q: f32,
    pub auto_tune: bool,
    pub manual_hz: f32,
    pub sensitivity: f32,
    pub target: SnareTarget,
    pub delta: bool,
}

impl Default for SnareParams {
    fn default() -> Self {
        Self {
            amount_db: 6.0,
            length_ms: 200.0,
            q: 6.0,
            auto_tune: true,
            manual_hz: 200.0,
            sensitivity: 0.75,
            target: SnareTarget::Ring,
            delta: false,
        }
    }
}

pub struct SnareResonance {
    fs: f64,
    p: SnareParams,
    body_hp: Biquad,
    body_lp: Biquad,
    wire_hp: Biquad,
    wire_lp: Biquad,
    kick_lp: Biquad,
    body_fast: f64,
    body_slow: f64,
    wire_fast: f64,
    wire_slow: f64,
    kick_fast: f64,
    kick_slow: f64,
    c_atk: f64,
    c_rel_fast: f64,
    c_atk_slow: f64,
    c_rel_slow: f64,
    sample: i64,
    last_body_onset: i64,
    last_wire_onset: i64,
    last_hit: i64,
    body_above: bool,
    wire_above: bool,
    candidate: bool,
    cand_start: i64,
    kick_base: f64,
    body_base: f64,
    kick_max: f64,
    body_max: f64,
    wire_peak: f64,
    hits: u32,
    history: Vec<f32>,
    hist_pos: usize,
    bin_hz: [f64; BINS],
    avg_diff: [f64; BINS],
    smooth: [f64; BINS],
    diff_this_hit: [f64; BINS],
    analysed_hits: u32,
    analysis_pending: bool,
    analysis_running: bool,
    pending_hit: i64,
    analysis_at: i64,
    next_bin: usize,
    post: Vec<f32>,
    pre: Vec<f32>,
    locked_hz: f32,
    body_hz: f32,
    ring_hz: f32,
    prominence_db: f32,
    peak: [Biquad; 2],
    f0: f64,
    gain_db: f64,
    envelope: f64,
    hold_left: i64,
    coef_countdown: i32,
    c_gate_atk: f64,
    c_gate_rel: f64,
}

impl SnareResonance {
    pub fn new(sample_rate: f64) -> Self {
        let fs = sample_rate;
        let mut s = Self {
            fs,
            p: SnareParams::default(),
            body_hp: Biquad::default(),
            body_lp: Biquad::default(),
            wire_hp: Biquad::default(),
            wire_lp: Biquad::default(),
            kick_lp: Biquad::default(),
            body_fast: 0.0,
            body_slow: 0.0,
            wire_fast: 0.0,
            wire_slow: 0.0,
            kick_fast: 0.0,
            kick_slow: 0.0,
            c_atk: coef(0.0005, fs),
            c_rel_fast: coef(0.030, fs),
            c_atk_slow: coef(0.040, fs),
            c_rel_slow: coef(0.300, fs),
            sample: 0,
            last_body_onset: -1_000_000,
            last_wire_onset: -1_000_000,
            last_hit: -1_000_000,
            body_above: false,
            wire_above: false,
            candidate: false,
            cand_start: 0,
            kick_base: 0.0,
            body_base: 0.0,
            kick_max: 0.0,
            body_max: 0.0,
            wire_peak: 0.0,
            hits: 0,
            history: vec![0.0; (HISTORY * fs) as usize],
            hist_pos: 0,
            bin_hz: [0.0; BINS],
            avg_diff: [0.0; BINS],
            smooth: [0.0; BINS],
            diff_this_hit: [0.0; BINS],
            analysed_hits: 0,
            analysis_pending: false,
            analysis_running: false,
            pending_hit: 0,
            analysis_at: 0,
            next_bin: 0,
            post: Vec::with_capacity(((POST_END - POST_START) * fs) as usize + 2),
            pre: Vec::with_capacity(((PRE_END - PRE_START) * fs) as usize + 2),
            locked_hz: 0.0,
            body_hz: 0.0,
            ring_hz: 0.0,
            prominence_db: 0.0,
            peak: [Biquad::default(); 2],
            f0: 200.0,
            gain_db: 0.0,
            envelope: 0.0,
            hold_left: 0,
            coef_countdown: 0,
            c_gate_atk: coef(0.003, fs),
            c_gate_rel: 0.0,
        };
        s.body_hp.highpass(fs, 150.0, 0.7071);
        s.body_lp.lowpass(fs, 350.0, 0.7071);
        s.wire_hp.highpass(fs, 2500.0, 0.7071);
        s.wire_lp.lowpass(fs, 8000.0f64.min(0.45 * fs), 0.7071);
        s.kick_lp.lowpass(fs, 90.0, 0.7071);
        let ratio = (700.0f64 / 130.0).powf(1.0 / (BINS - 1) as f64);
        for k in 0..BINS {
            s.bin_hz[k] = 130.0 * ratio.powi(k as i32);
        }
        s.set_params(SnareParams::default());
        s.reset();
        s
    }

    pub fn locked_hz(&self) -> f32 {
        self.locked_hz
    }
    pub fn body_hz(&self) -> f32 {
        self.body_hz
    }
    pub fn ring_hz(&self) -> f32 {
        self.ring_hz
    }
    pub fn current_hz(&self) -> f32 {
        self.f0 as f32
    }
    pub fn hit_count(&self) -> u32 {
        self.hits
    }
    pub fn boost_db(&self) -> f32 {
        self.gain_db as f32
    }

    pub fn set_params(&mut self, p: SnareParams) {
        self.p = p;
        self.p.amount_db = self.p.amount_db.clamp(0.0, 12.0);
        self.p.length_ms = self.p.length_ms.clamp(50.0, 600.0);
        self.p.q = self.p.q.clamp(2.0, 12.0);
        self.p.manual_hz = self.p.manual_hz.clamp(120.0, 800.0);
        self.p.sensitivity = self.p.sensitivity.clamp(0.0, 1.0);
        self.c_gate_rel = coef(self.p.length_ms as f64 * 1e-3, self.fs);
        self.choose();
        if !self.p.auto_tune {
            self.f0 = self.p.manual_hz as f64;
        } else if self.locked_hz > 0.0 {
            self.f0 = self.locked_hz as f64;
        }
        self.coef_countdown = 0;
    }

    pub fn reset_tuning(&mut self) {
        self.avg_diff = [0.0; BINS];
        self.analysed_hits = 0;
        self.locked_hz = 0.0;
        self.body_hz = 0.0;
        self.ring_hz = 0.0;
        self.prominence_db = 0.0;
        self.analysis_pending = false;
        self.analysis_running = false;
    }

    pub fn reset(&mut self) {
        for b in [&mut self.body_hp, &mut self.body_lp, &mut self.wire_hp, &mut self.wire_lp, &mut self.kick_lp] {
            b.reset();
        }
        self.body_fast = 0.0;
        self.body_slow = 0.0;
        self.wire_fast = 0.0;
        self.wire_slow = 0.0;
        self.kick_fast = 0.0;
        self.kick_slow = 0.0;
        self.sample = 0;
        self.last_body_onset = -1_000_000;
        self.last_wire_onset = -1_000_000;
        self.last_hit = -1_000_000;
        self.body_above = false;
        self.wire_above = false;
        self.candidate = false;
        self.history.iter_mut().for_each(|v| *v = 0.0);
        self.hist_pos = 0;
        self.analysis_pending = false;
        self.analysis_running = false;
        self.peak[0].reset();
        self.peak[1].reset();
        self.gain_db = 0.0;
        self.envelope = 0.0;
        self.hold_left = 0;
        self.coef_countdown = 0;
        self.update_peak_coefs(0.0);
    }

    fn update_peak_coefs(&mut self, gain_db: f64) {
        let a = 10.0f64.powf(gain_db / 40.0);
        let w = 2.0 * PI * self.f0.min(0.45 * self.fs) / self.fs;
        let (c, s) = (w.cos(), w.sin());
        let alpha = s / (2.0 * self.p.q as f64);
        let a0 = 1.0 + alpha / a;
        for b in self.peak.iter_mut() {
            b.b0 = (1.0 + alpha * a) / a0;
            b.b1 = -2.0 * c / a0;
            b.b2 = (1.0 - alpha * a) / a0;
            b.a1 = -2.0 * c / a0;
            b.a2 = (1.0 - alpha / a) / a0;
        }
    }

    fn start_analysis(&mut self, hit: i64) {
        self.pending_hit = hit;
        self.analysis_at = hit + (POST_END * self.fs) as i64 + 1;
        self.analysis_pending = true;
    }

    /// Copy [from, to) (absolute sample indices) out of the ring buffer, without allocating.
    fn copy_window(&self, from: i64, to: i64, out: &mut Vec<f32>) {
        let n = (to - from).max(0) as usize;
        out.clear();
        let size = self.history.len() as i64;
        for i in 0..n as i64 {
            let age = self.sample - (from + i);
            let mut idx = self.hist_pos as i64 - age;
            while idx < 0 {
                idx += size;
            }
            out.push(self.history[(idx % size) as usize]);
        }
    }

    fn step_analysis(&mut self, bins_this_call: usize) {
        if self.next_bin == 0 {
            let fs = self.fs;
            let mut post = std::mem::take(&mut self.post);
            let mut pre = std::mem::take(&mut self.pre);
            self.copy_window(self.pending_hit + (POST_START * fs) as i64, self.pending_hit + (POST_END * fs) as i64, &mut post);
            self.copy_window(self.pending_hit + (PRE_START * fs) as i64, self.pending_hit + (PRE_END * fs) as i64, &mut pre);
            self.post = post;
            self.pre = pre;
        }
        let end = BINS.min(self.next_bin + bins_this_call);
        for k in self.next_bin..end {
            let a = goertzel_power(&self.post, self.bin_hz[k], self.fs);
            let b = goertzel_power(&self.pre, self.bin_hz[k], self.fs);
            self.diff_this_hit[k] = 10.0 * ((a + 1e-12) / (b + 1e-12)).log10();
        }
        self.next_bin = end;
        if self.next_bin >= BINS {
            self.finish_analysis();
        }
    }

    fn finish_analysis(&mut self) {
        self.analysis_running = false;
        self.next_bin = 0;
        let mut sorted = self.diff_this_hit;
        let median = nth(&mut sorted, BINS / 2);
        self.analysed_hits += 1;
        let alpha = 0.04f64.max(1.0 / self.analysed_hits as f64);
        for k in 0..BINS {
            let d = (self.diff_this_hit[k] - median).clamp(-20.0, 30.0);
            self.avg_diff[k] += (d - self.avg_diff[k]) * alpha;
        }
        if self.analysed_hits < LOCK_HITS {
            return;
        }
        for k in 0..BINS {
            let l = self.avg_diff[k.saturating_sub(1)];
            let r = self.avg_diff[(k + 1).min(BINS - 1)];
            self.smooth[k] = 0.25 * l + 0.5 * self.avg_diff[k] + 0.25 * r;
        }
        // fundamental (body), 130-300 Hz, must stand clear of the median
        let mut body = [0.0f64; BINS];
        let mut n_body = 0;
        for k in 0..BINS {
            if self.bin_hz[k] <= 300.0 {
                body[n_body] = self.smooth[k];
                n_body += 1;
            }
        }
        let body_median = nth(&mut body[..n_body], n_body / 2);
        let b = match self.peak_in(130.0, 300.0) {
            Some(b) => b,
            None => return,
        };
        self.prominence_db = (self.smooth[b] - body_median) as f32;
        if (self.prominence_db as f64) < LOCK_PROMINENCE_DB {
            return;
        }
        self.body_hz = self.refine(b) as f32;
        // ring mode at 1.5-1.85x; only switch for a peak 1 dB stronger
        let lo = 300.0f64.max(1.5 * self.body_hz as f64);
        let hi = 700.0f64.min(1.85 * self.body_hz as f64);
        if lo < hi {
            if let Some(r) = self.peak_in(lo, hi) {
                let ring = self.ring_hz as f64;
                let current_valid = ring >= lo && ring <= hi;
                if !current_valid || self.smooth[r] > self.smooth[self.bin_of(ring)] + 1.0 {
                    self.ring_hz = self.refine(r) as f32;
                }
            }
        }
        self.choose();
    }

    fn refine(&self, best: usize) -> f64 {
        let mut offset = 0.0;
        if best > 0 && best < BINS - 1 {
            let (l, m, r) = (self.smooth[best - 1], self.smooth[best], self.smooth[best + 1]);
            let den = l - 2.0 * m + r;
            if den < 0.0 {
                offset = (0.5 * (l - r) / den).clamp(-0.5, 0.5);
            }
        }
        self.bin_hz[best] * (self.bin_hz[1] / self.bin_hz[0]).powf(offset)
    }

    fn peak_in(&self, lo: f64, hi: f64) -> Option<usize> {
        let mut best: Option<usize> = None;
        for k in 0..BINS {
            if self.bin_hz[k] >= lo && self.bin_hz[k] <= hi && best.map_or(true, |b| self.smooth[k] > self.smooth[b]) {
                best = Some(k);
            }
        }
        best
    }

    fn bin_of(&self, hz: f64) -> usize {
        let mut best = 0;
        for k in 1..BINS {
            if (self.bin_hz[k] / hz).ln().abs() < (self.bin_hz[best] / hz).ln().abs() {
                best = k;
            }
        }
        best
    }

    fn choose(&mut self) {
        let target = if self.p.target == SnareTarget::Body { self.body_hz } else { self.ring_hz };
        if target <= 0.0 {
            self.locked_hz = 0.0;
            return;
        }
        self.locked_hz = target;
        if self.p.auto_tune {
            self.f0 = self.locked_hz as f64;
            self.coef_countdown = 0;
        }
    }

    pub fn process(&mut self, buf: &mut [f32], channels: usize) {
        if channels == 0 || channels > 2 {
            return;
        }
        let fs = self.fs;
        let onset_db = 11.0 - 6.0 * self.p.sensitivity as f64;
        let pair = (PAIR_WINDOW * fs) as i64;
        let refractory = (REFRACTORY * fs) as i64;
        let hold_samples = (HOLD * fs) as i64;
        let confirm = (CONFIRM * fs) as i64;
        let tuned = !self.p.auto_tune || self.locked_hz > 0.0;
        let hist_len = self.history.len();

        for frame in buf.chunks_exact_mut(channels) {
            let mono = if channels > 1 { 0.5 * (frame[0] as f64 + frame[1] as f64) } else { frame[0] as f64 };
            self.history[self.hist_pos] = mono as f32;
            self.hist_pos = (self.hist_pos + 1) % hist_len;
            self.sample += 1;

            let body = self.body_lp.run(self.body_hp.run(mono)).abs();
            let wire = self.wire_lp.run(self.wire_hp.run(mono)).abs();
            let kick = self.kick_lp.run(mono).abs();
            self.body_fast += (body - self.body_fast) * if body > self.body_fast { self.c_atk } else { self.c_rel_fast };
            self.body_slow += (body - self.body_slow) * if body > self.body_slow { self.c_atk_slow } else { self.c_rel_slow };
            self.wire_fast += (wire - self.wire_fast) * if wire > self.wire_fast { self.c_atk } else { self.c_rel_fast };
            self.wire_slow += (wire - self.wire_slow) * if wire > self.wire_slow { self.c_atk_slow } else { self.c_rel_slow };
            self.kick_fast += (kick - self.kick_fast) * if kick > self.kick_fast { self.c_atk } else { self.c_rel_fast };
            self.kick_slow += (kick - self.kick_slow) * if kick > self.kick_slow { self.c_atk_slow } else { self.c_rel_slow };

            let body_on = db(self.body_fast) - db(self.body_slow);
            let wire_on = db(self.wire_fast) - db(self.wire_slow);
            let body_now = body_on > onset_db && self.body_fast > 1e-4;
            let wire_now = wire_on > onset_db && self.wire_fast > 3e-5;
            if body_now && !self.body_above {
                self.last_body_onset = self.sample;
            }
            if wire_now && !self.wire_above {
                self.last_wire_onset = self.sample;
            }
            self.body_above = body_now;
            self.wire_above = wire_now;

            let paired = (self.last_body_onset - self.last_wire_onset).abs() <= pair
                && self.sample - self.last_body_onset.max(self.last_wire_onset) <= pair;
            if paired && !self.candidate && self.sample - self.last_hit > refractory {
                self.candidate = true;
                self.cand_start = self.last_body_onset.min(self.last_wire_onset);
                self.kick_base = self.kick_slow;
                self.body_base = self.body_slow;
                self.kick_max = 0.0;
                self.body_max = 0.0;
                self.wire_peak = 0.0;
            }
            if self.candidate {
                self.kick_max = self.kick_max.max(self.kick_fast);
                self.body_max = self.body_max.max(self.body_fast);
                self.wire_peak = self.wire_peak.max(self.wire_fast);
                if self.sample - self.cand_start >= confirm {
                    self.candidate = false;
                    let not_kick = self.body_max - self.body_base > self.kick_max - self.kick_base;
                    let wires_ring = self.wire_fast >= WIRE_SUSTAIN * self.wire_peak;
                    if not_kick && wires_ring {
                        if self.analysis_pending && self.cand_start - self.pending_hit < (POST_END * fs) as i64 {
                            self.analysis_pending = false;
                        }
                        let isolated = self.cand_start - self.last_hit > (-PRE_START * fs) as i64;
                        self.last_hit = self.cand_start;
                        self.hits += 1;
                        self.hold_left = hold_samples;
                        if self.p.auto_tune && isolated && !self.analysis_pending && !self.analysis_running {
                            self.start_analysis(self.cand_start);
                        }
                    }
                }
            }

            let target = if self.hold_left > 0 { 1.0 } else { 0.0 };
            if self.hold_left > 0 {
                self.hold_left -= 1;
            }
            self.envelope += (target - self.envelope) * if target > self.envelope { self.c_gate_atk } else { self.c_gate_rel };
            self.gain_db = if tuned { self.p.amount_db as f64 * self.envelope } else { 0.0 };
            self.coef_countdown -= 1;
            if self.coef_countdown <= 0 {
                self.update_peak_coefs(self.gain_db);
                self.coef_countdown = 16;
            }
            for (c, s) in frame.iter_mut().enumerate() {
                let x = *s as f64;
                let y = self.peak[c].run(x);
                *s = if self.p.delta { (y - x) as f32 } else { y as f32 };
            }

            if self.analysis_pending && self.sample >= self.analysis_at {
                self.analysis_pending = false;
                self.analysis_running = true;
                self.next_bin = 0;
            }
        }
        if self.analysis_running {
            self.step_analysis(12);
        }
    }
}
