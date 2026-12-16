//! FET compressor modelled on PittPlayer's (1176-style): feedback detector,
//! ratio buttons that also move threshold and knee, 20-800 us attack,
//! 50-1100 ms two-stage release, light JFET colour, automatic makeup.
//! Runs inside the oversampler (default 8x).
use super::oversampler::Oversampler;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FetRatio {
    R4,
    R8,
    R12,
    R20,
    All,
}

impl FetRatio {
    pub fn from_code(code: i32) -> Self {
        match code {
            1 => Self::R8,
            2 => Self::R12,
            3 => Self::R20,
            4 => Self::All,
            _ => Self::R4,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct FetParams {
    pub input_db: f32,
    pub output_db: f32,
    pub attack_us: f32,
    pub release_ms: f32,
    pub ratio: FetRatio,
    pub auto_makeup: bool,
    pub delta: bool,
    pub colour: f32,
}

impl Default for FetParams {
    fn default() -> Self {
        Self {
            input_db: 0.0,
            output_db: 0.0,
            attack_us: 250.0,
            release_ms: 300.0,
            ratio: FetRatio::R4,
            auto_makeup: true,
            delta: false,
            colour: 1.0,
        }
    }
}

/// Detector reads hotter than the displayed threshold (1176 side-chain gain);
/// calibrated against PittPlayer's meter (verse 8-10 dB, chorus 13-15 dB GR).
const DETECTOR_GAIN_DB: f32 = 7.0;

#[inline]
fn db_to_lin(db: f32) -> f32 {
    10.0f32.powf(db / 20.0)
}
#[inline]
fn lin_to_db(v: f32) -> f32 {
    20.0 * v.max(1e-6).log10()
}
fn one_pole(seconds: f64, fs: f64) -> f32 {
    (1.0 - (-1.0 / (seconds.max(1e-7) * fs)).exp()) as f32
}

/// (threshold, knee, ratio, colour)
fn shape_for(r: FetRatio) -> (f32, f32, f32, f32) {
    match r {
        FetRatio::R4 => (-18.0, 6.0, 4.0, 1.0),
        FetRatio::R8 => (-16.0, 4.5, 8.0, 1.1),
        FetRatio::R12 => (-14.0, 3.0, 12.0, 1.2),
        FetRatio::R20 => (-12.0, 2.0, 20.0, 1.3),
        FetRatio::All => (-20.0, 9.0, 16.0, 3.0),
    }
}

pub struct FetCompressor {
    fs: f64,
    fs_os: f64,
    channels: usize,
    factor: usize,
    p: FetParams,
    os: Oversampler,
    threshold_db: f32,
    knee_db: f32,
    slope: f32,
    colour_amount: f32,
    a_att: f32,
    a_rel: f32,
    a_charge: f32,
    a_slow_rel: f32,
    in_gain: f32,
    out_gain: f32,
    makeup_db: f32,
    gr_fast: f32,
    gr_slow: f32,
    gr_out: f32,
    prev_core: [f32; 2],
    dc_x: [f32; 2],
    dc_y: [f32; 2],
    dc_coef: f32,
    os_buf: [[f32; 8]; 2],
}

impl FetCompressor {
    pub fn new(sample_rate: f64, channels: usize, oversample: usize) -> Self {
        let os = Oversampler::new(sample_rate, channels.max(1), oversample);
        let factor = os.factor();
        let mut c = Self {
            fs: sample_rate,
            fs_os: sample_rate * factor as f64,
            channels: channels.clamp(1, 2),
            factor,
            p: FetParams::default(),
            os,
            threshold_db: -18.0,
            knee_db: 6.0,
            slope: 3.0,
            colour_amount: 1.0,
            a_att: 0.0,
            a_rel: 0.0,
            a_charge: 0.0,
            a_slow_rel: 0.0,
            in_gain: 1.0,
            out_gain: 1.0,
            makeup_db: 0.0,
            gr_fast: 0.0,
            gr_slow: 0.0,
            gr_out: 0.0,
            prev_core: [0.0; 2],
            dc_x: [0.0; 2],
            dc_y: [0.0; 2],
            dc_coef: (-2.0 * std::f64::consts::PI * 5.0 / sample_rate).exp() as f32,
            os_buf: [[0.0; 8]; 2],
        };
        c.update_coefficients();
        c
    }

    pub fn set_params(&mut self, p: FetParams) {
        self.p = p;
        self.update_coefficients();
    }

    pub fn reset(&mut self) {
        self.gr_fast = 0.0;
        self.gr_slow = 0.0;
        self.gr_out = 0.0;
        self.prev_core = [0.0; 2];
        self.dc_x = [0.0; 2];
        self.dc_y = [0.0; 2];
        self.os.reset();
    }

    pub fn gain_reduction_db(&self) -> f32 {
        self.gr_out
    }
    pub fn makeup_db(&self) -> f32 {
        self.makeup_db
    }
    pub fn latency_samples(&self) -> f64 {
        self.os.latency_samples()
    }
    pub fn oversample(&self) -> usize {
        self.factor
    }
    pub fn sample_rate(&self) -> f64 {
        self.fs
    }

    fn update_coefficients(&mut self) {
        let (t, k, r, col) = shape_for(self.p.ratio);
        self.threshold_db = t;
        self.knee_db = k;
        self.slope = r - 1.0;
        self.colour_amount = col * self.p.colour;
        let attack = self.p.attack_us.clamp(20.0, 800.0) as f64 * 1e-6;
        let release = self.p.release_ms.clamp(50.0, 1100.0) as f64 * 1e-3;
        self.a_att = one_pole(attack, self.fs_os);
        self.a_rel = one_pole(release, self.fs_os);
        self.a_charge = one_pole(0.8, self.fs_os);
        self.a_slow_rel = one_pole((release * 5.0).clamp(0.6, 4.0), self.fs_os);
        self.in_gain = db_to_lin(self.p.input_db);
        self.makeup_db = if self.p.auto_makeup { self.solve_makeup() } else { 0.0 };
        self.out_gain = db_to_lin(self.makeup_db + self.p.output_db);
    }

    #[inline]
    fn static_gr(&self, level_db: f32) -> f32 {
        let over = level_db + DETECTOR_GAIN_DB - self.threshold_db;
        let half = 0.5 * self.knee_db;
        if over <= -half {
            return 0.0;
        }
        if over < half {
            let t = over + half;
            return self.slope * t * t / (2.0 * self.knee_db);
        }
        self.slope * over
    }

    /// Makeup that puts a 0 dBFS source peak back at 0 dBFS (O = L - gr(O)).
    fn solve_makeup(&self) -> f32 {
        let l = self.p.input_db;
        let (mut lo, mut hi) = (-60.0f32, l);
        for _ in 0..60 {
            let mid = 0.5 * (lo + hi);
            if mid + self.static_gr(mid) > l {
                hi = mid
            } else {
                lo = mid
            }
        }
        -0.5 * (lo + hi)
    }

    /// Interleaved in place. `channels` must be 1 or 2.
    pub fn process(&mut self, buf: &mut [f32], channels: usize) {
        if channels == 0 || channels > 2 {
            return;
        }
        let ch = channels.min(self.channels);
        let c2 = 0.08 * self.colour_amount;
        let c3 = 0.03 * self.colour_amount;
        for frame in buf.chunks_exact_mut(channels) {
            for c in 0..ch {
                let x = frame[c] * self.in_gain;
                let mut tmp = [0.0f32; 8];
                self.os.up(c, x, &mut tmp);
                self.os_buf[c] = tmp;
            }
            for k in 0..self.factor {
                let mut det = 0.0f32;
                for c in 0..ch {
                    det = det.max(self.prev_core[c].abs());
                }
                let target = self.static_gr(lin_to_db(det));
                self.gr_fast += (target - self.gr_fast) * if target > self.gr_fast { self.a_att } else { self.a_rel };
                self.gr_slow += (self.gr_fast - self.gr_slow)
                    * if self.gr_fast > self.gr_slow { self.a_charge } else { self.a_slow_rel };
                let gr = self.gr_fast.max(self.gr_slow);
                let g = db_to_lin(-gr);
                let gr_norm = (gr / 20.0).min(1.0);
                for c in 0..ch {
                    let x = self.os_buf[c][k];
                    let mut y = x * g;
                    self.prev_core[c] = y;
                    y += c2 * gr_norm * y * y;
                    y -= c3 * y * y * y;
                    self.os_buf[c][k] = if self.p.delta { x - y } else { y };
                }
                self.gr_out = gr;
            }
            for c in 0..ch {
                let tmp = self.os_buf[c];
                let y = self.os.down(c, &tmp[..self.factor]);
                let out = y - self.dc_x[c] + self.dc_coef * self.dc_y[c];
                self.dc_x[c] = y;
                self.dc_y[c] = out;
                frame[c] = out * if self.p.delta { 1.0 } else { self.out_gain };
            }
        }
    }
}
