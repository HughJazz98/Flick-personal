//! Psychoacoustic bass: 2nd/3rd/4th harmonics of the bass below 60/80/120 Hz,
//! built from the bass's own phase and amplitude (90-degree allpass pair), added
//! on top so earbuds and small drivers imply the missing fundamental.
use super::biquad::Biquad;

const W2: f64 = 1.0;
const W3: f64 = 0.7;
const W4: f64 = 0.45;
const AMP_FLOOR: f64 = 1e-7;
const A1: [f64; 4] = [0.6923878, 0.9360654322959, 0.9882295226860, 0.9987488452737];
const A2: [f64; 4] = [0.4021921162426, 0.8561710882420, 0.9722909545651, 0.9952884791278];

#[derive(Default)]
struct HilbertPair {
    x1: [[f64; 2]; 4],
    y1: [[f64; 2]; 4],
    x2: [[f64; 2]; 4],
    y2: [[f64; 2]; 4],
    delayed: f64,
}

#[inline]
fn allpass_stage(a: f64, x: f64, xs: &mut [f64; 2], ys: &mut [f64; 2]) -> f64 {
    let y = a * a * (x + ys[1]) - xs[1];
    xs[1] = xs[0];
    xs[0] = x;
    ys[1] = ys[0];
    ys[0] = y;
    y
}

impl HilbertPair {
    #[inline]
    fn run(&mut self, x: f64) -> (f64, f64) {
        let (mut u, mut v) = (x, x);
        for k in 0..4 {
            u = allpass_stage(A1[k], u, &mut self.x1[k], &mut self.y1[k]);
        }
        for k in 0..4 {
            v = allpass_stage(A2[k], v, &mut self.x2[k], &mut self.y2[k]);
        }
        let i = self.delayed;
        self.delayed = u;
        (i, v)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct BassParams {
    pub cutoff_hz: f32,
    pub amount: f32,
    pub delta: bool,
}

impl Default for BassParams {
    fn default() -> Self {
        Self { cutoff_hz: 80.0, amount: 0.5, delta: false }
    }
}

pub struct PsychoBass {
    fs: f64,
    p: BassParams,
    lp: [Biquad; 2],
    hp: [Biquad; 2],
    top: Biquad,
    hilbert: HilbertPair,
    decimation: usize,
    phase_counter: usize,
    held: f64,
}

impl PsychoBass {
    pub fn new(sample_rate: f64) -> Self {
        let mut b = Self {
            fs: sample_rate,
            p: BassParams::default(),
            lp: [Biquad::default(); 2],
            hp: [Biquad::default(); 2],
            top: Biquad::default(),
            hilbert: HilbertPair::default(),
            decimation: 1,
            phase_counter: 0,
            held: 0.0,
        };
        b.design();
        b
    }

    pub fn set_params(&mut self, p: BassParams) {
        let redesign = p.cutoff_hz != self.p.cutoff_hz;
        self.p = p;
        self.p.amount = self.p.amount.clamp(0.0, 1.0);
        if redesign {
            self.design();
        }
    }

    fn design(&mut self) {
        let fc = (self.p.cutoff_hz as f64).clamp(30.0, 250.0);
        self.lp[0].lowpass(self.fs, fc, 0.5412);
        self.lp[1].lowpass(self.fs, fc, 1.3066);
        self.hp[0].highpass(self.fs, fc, 0.5412);
        self.hp[1].highpass(self.fs, fc, 1.3066);
        self.top.lowpass(self.fs, (fc * 6.0).min(0.45 * self.fs), 0.7071);
        self.decimation = ((self.fs / 48000.0).round() as usize).max(1);
    }

    pub fn reset(&mut self) {
        self.lp.iter_mut().for_each(Biquad::reset);
        self.hp.iter_mut().for_each(Biquad::reset);
        self.top.reset();
        self.hilbert = HilbertPair::default();
        self.phase_counter = 0;
        self.held = 0.0;
    }

    pub fn process(&mut self, buf: &mut [f32], channels: usize) {
        if channels == 0 || channels > 2 {
            return;
        }
        let gain = self.p.amount as f64;
        for frame in buf.chunks_exact_mut(channels) {
            let mid = if channels > 1 { 0.5 * (frame[0] as f64 + frame[1] as f64) } else { frame[0] as f64 };
            let b0 = self.lp[0].run(mid);
            let bass = self.lp[1].run(b0);
            if self.phase_counter == 0 {
                let (i, q) = self.hilbert.run(bass);
                let amp = i.hypot(q);
                self.held = if amp > AMP_FLOOR {
                    let (c1, s1) = (i / amp, q / amp);
                    let (c2, s2) = (c1 * c1 - s1 * s1, 2.0 * c1 * s1);
                    let c3 = c2 * c1 - s2 * s1;
                    let c4 = c2 * c2 - s2 * s2;
                    amp * (W2 * c2 + W3 * c3 + W4 * c4)
                } else {
                    0.0
                };
            }
            self.phase_counter += 1;
            if self.phase_counter >= self.decimation {
                self.phase_counter = 0;
            }
            let h0 = self.hp[0].run(self.held);
            let h1 = self.hp[1].run(h0);
            let h = self.top.run(h1) * gain;
            for s in frame.iter_mut() {
                *s = if self.p.delta { h as f32 } else { (*s as f64 + h) as f32 };
            }
        }
    }
}
