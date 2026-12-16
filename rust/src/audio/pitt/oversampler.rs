//! Cascaded 2x halfband stages (linear-phase FIR, Kaiser window); factor 1/2/4/8.
//! Only the effect between `up` and `down` runs at the high rate.
use std::f64::consts::PI;

fn bessel_i0(x: f64) -> f64 {
    let (mut sum, mut term) = (1.0f64, 1.0f64);
    for k in 1..64 {
        let t = x / (2.0 * k as f64);
        term *= t * t;
        sum += term;
        if term < 1e-14 * sum {
            break;
        }
    }
    sum
}

/// Halfband lowpass at fs_high/4; length 4K+3 so the edge taps are non-zero.
fn design_halfband(transition_norm: f64, atten_db: f64) -> Vec<f64> {
    let beta = if atten_db > 50.0 {
        0.1102 * (atten_db - 8.7)
    } else {
        0.5842 * (atten_db - 21.0).powf(0.4) + 0.07886 * (atten_db - 21.0)
    };
    let dw = 2.0 * PI * transition_norm;
    let needed = ((atten_db - 8.0) / (2.285 * dw)).ceil() as i32 + 1;
    let mut len = 3i32;
    while len < needed {
        len += 4;
    }
    let c = (len - 1) / 2;
    let i0b = bessel_i0(beta);
    let mut h = vec![0.0f64; len as usize];
    let mut sum = 0.0;
    for n in 0..len {
        let m = n - c;
        let s = if m == 0 { 0.5 } else { (PI * m as f64 * 0.5).sin() / (PI * m as f64) };
        let r = 2.0 * n as f64 / (len - 1) as f64 - 1.0;
        let w = bessel_i0(beta * (1.0 - r * r).max(0.0).sqrt()) / i0b;
        h[n as usize] = s * w;
        sum += h[n as usize];
    }
    for v in h.iter_mut() {
        *v /= sum;
    }
    h
}

/// History with doubled storage so reads are contiguous: data()[i] = i pushes ago.
#[derive(Clone)]
struct History {
    buf: Vec<f32>,
    n: usize,
    pos: usize,
}

impl History {
    fn new(n: usize) -> Self {
        Self { buf: vec![0.0; 2 * n], n, pos: 0 }
    }
    #[inline]
    fn push(&mut self, v: f32) {
        self.pos = if self.pos == 0 { self.n - 1 } else { self.pos - 1 };
        self.buf[self.pos] = v;
        self.buf[self.pos + self.n] = v;
    }
    #[inline]
    fn data(&self) -> &[f32] {
        &self.buf[self.pos..self.pos + self.n]
    }
    fn clear(&mut self) {
        self.buf.iter_mut().for_each(|v| *v = 0.0);
    }
}

struct HalfbandStage {
    up0: Vec<f32>,
    up1: Vec<f32>,
    down: Vec<f32>,
    up_hist: Vec<History>,
    down_hist: Vec<History>,
}

impl HalfbandStage {
    fn new(h: &[f64], channels: usize) -> Self {
        let mut up0 = Vec::new();
        let mut up1 = Vec::new();
        for (i, &v) in h.iter().enumerate() {
            if i % 2 == 0 { up0.push((2.0 * v) as f32) } else { up1.push((2.0 * v) as f32) }
        }
        let down: Vec<f32> = h.iter().map(|&v| v as f32).collect();
        Self {
            up_hist: (0..channels).map(|_| History::new(up0.len())).collect(),
            down_hist: (0..channels).map(|_| History::new(h.len())).collect(),
            up0,
            up1,
            down,
        }
    }
    #[inline]
    fn up(&mut self, ch: usize, x: f32, out: &mut [f32]) {
        let hs = &mut self.up_hist[ch];
        hs.push(x);
        let d = hs.data();
        let mut a = 0.0f32;
        let mut b = 0.0f32;
        for (i, c) in self.up0.iter().enumerate() {
            a += c * d[i];
        }
        for (i, c) in self.up1.iter().enumerate() {
            b += c * d[i];
        }
        out[0] = a;
        out[1] = b;
    }
    #[inline]
    fn down(&mut self, ch: usize, x0: f32, x1: f32) -> f32 {
        let hs = &mut self.down_hist[ch];
        hs.push(x0);
        hs.push(x1);
        let d = hs.data();
        let mut acc = 0.0f32;
        for (i, c) in self.down.iter().enumerate() {
            acc += c * d[i];
        }
        acc
    }
    fn len(&self) -> usize {
        self.down.len()
    }
    fn reset(&mut self) {
        self.up_hist.iter_mut().for_each(History::clear);
        self.down_hist.iter_mut().for_each(History::clear);
    }
}

pub struct Oversampler {
    factor: usize,
    stages: Vec<HalfbandStage>,
    a: [f32; 8],
    b: [f32; 8],
}

impl Oversampler {
    /// factor: 1, 2, 4 or 8. Passband flat to min(20 kHz, 0.4535 * fs).
    pub fn new(sample_rate: f64, channels: usize, factor: usize) -> Self {
        let factor = match factor { 1 | 2 | 4 | 8 => factor, _ => 8 };
        let pass = 20000.0f64.min(0.4535 * sample_rate);
        let mut stages = Vec::new();
        let mut fs_low = sample_rate;
        let mut f = 1;
        while f < factor {
            let fs_high = fs_low * 2.0;
            let transition = (fs_low - 2.0 * pass) / fs_high;
            stages.push(HalfbandStage::new(&design_halfband(transition, 110.0), channels));
            fs_low = fs_high;
            f *= 2;
        }
        Self { factor, stages, a: [0.0; 8], b: [0.0; 8] }
    }

    pub fn factor(&self) -> usize {
        self.factor
    }

    /// Source-rate latency (samples) of up() followed by down().
    pub fn latency_samples(&self) -> f64 {
        let (mut lat, mut scale) = (0.0, 1.0);
        for st in &self.stages {
            scale *= 0.5;
            lat += (st.len() - 1) as f64 * scale;
        }
        lat
    }

    /// One source-rate sample in, `factor` samples out.
    #[inline]
    pub fn up(&mut self, ch: usize, x: f32, out: &mut [f32]) {
        if self.factor == 1 {
            out[0] = x;
            return;
        }
        self.a[0] = x;
        let mut n = 1;
        let mut in_a = true;
        for st in self.stages.iter_mut() {
            for i in 0..n {
                if in_a {
                    let x = self.a[i];
                    st.up(ch, x, &mut self.b[2 * i..2 * i + 2]);
                } else {
                    let x = self.b[i];
                    st.up(ch, x, &mut self.a[2 * i..2 * i + 2]);
                }
            }
            in_a = !in_a;
            n *= 2;
        }
        out[..n].copy_from_slice(if in_a { &self.a[..n] } else { &self.b[..n] });
    }

    /// `factor` samples in, one source-rate sample out.
    #[inline]
    pub fn down(&mut self, ch: usize, input: &[f32]) -> f32 {
        if self.factor == 1 {
            return input[0];
        }
        self.a[..self.factor].copy_from_slice(&input[..self.factor]);
        let mut n = self.factor;
        let mut in_a = true;
        for s in (0..self.stages.len()).rev() {
            for i in 0..n / 2 {
                if in_a {
                    let (x0, x1) = (self.a[2 * i], self.a[2 * i + 1]);
                    self.b[i] = self.stages[s].down(ch, x0, x1);
                } else {
                    let (x0, x1) = (self.b[2 * i], self.b[2 * i + 1]);
                    self.a[i] = self.stages[s].down(ch, x0, x1);
                }
            }
            in_a = !in_a;
            n /= 2;
        }
        if in_a { self.a[0] } else { self.b[0] }
    }

    pub fn reset(&mut self) {
        self.stages.iter_mut().for_each(HalfbandStage::reset);
    }
}
