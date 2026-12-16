//! Sound Protection: stereo-linked 1.5 ms lookahead peak limiter. Nothing leaves
//! above the ceiling; below it the audio is only delayed (gain exactly 1.0).

#[derive(Clone, Copy, Debug)]
pub struct LimiterParams {
    pub ceiling_db: f32,
    pub release_ms: f32,
}

impl Default for LimiterParams {
    fn default() -> Self {
        Self { ceiling_db: -1.0, release_ms: 80.0 }
    }
}

pub struct Limiter {
    fs: f64,
    lookahead: usize,
    p: LimiterParams,
    ceiling: f32,
    release_coef: f64,
    delay: [Vec<f32>; 2],
    need: Vec<f64>,
    held: Vec<f64>,
    pos: usize,
    released: f64,
    box_sum: f64,
    box_refresh: u32,
    gr_db: f32,
}

impl Limiter {
    pub fn new(sample_rate: f64) -> Self {
        let lookahead = ((0.0015 * sample_rate).round() as usize).max(2);
        let mut l = Self {
            fs: sample_rate,
            lookahead,
            p: LimiterParams::default(),
            ceiling: 1.0,
            release_coef: 0.0,
            delay: [vec![0.0; lookahead], vec![0.0; lookahead]],
            need: vec![1.0; lookahead],
            held: vec![1.0; lookahead],
            pos: 0,
            released: 1.0,
            box_sum: lookahead as f64,
            box_refresh: 0,
            gr_db: 0.0,
        };
        l.set_params(LimiterParams::default());
        l
    }

    pub fn set_params(&mut self, p: LimiterParams) {
        self.p = p;
        self.p.ceiling_db = self.p.ceiling_db.clamp(-12.0, 0.0);
        self.p.release_ms = self.p.release_ms.clamp(10.0, 1000.0);
        self.ceiling = 10.0f32.powf(self.p.ceiling_db / 20.0);
        self.release_coef = 1.0 - (-1.0 / (self.p.release_ms as f64 * 1e-3 * self.fs)).exp();
    }

    pub fn reset(&mut self) {
        for d in self.delay.iter_mut() {
            d.iter_mut().for_each(|v| *v = 0.0);
        }
        self.need.iter_mut().for_each(|v| *v = 1.0);
        self.held.iter_mut().for_each(|v| *v = 1.0);
        self.pos = 0;
        self.released = 1.0;
        self.box_sum = self.lookahead as f64;
        self.box_refresh = 0;
        self.gr_db = 0.0;
    }

    pub fn latency_samples(&self) -> usize {
        self.lookahead - 1
    }
    pub fn gain_reduction_db(&self) -> f32 {
        self.gr_db
    }

    pub fn process(&mut self, buf: &mut [f32], channels: usize) {
        if channels == 0 || channels > 2 {
            return;
        }
        let l = self.lookahead;
        let mut min_gain = 1.0f64;
        for frame in buf.chunks_exact_mut(channels) {
            let mut peak = 0.0f32;
            for s in frame.iter() {
                peak = peak.max(s.abs());
            }
            self.need[self.pos] = if peak > self.ceiling { (self.ceiling / peak) as f64 } else { 1.0 };
            let mut window_min = 1.0f64;
            for &v in self.need.iter() {
                window_min = window_min.min(v);
            }
            self.released = if window_min < self.released {
                window_min
            } else {
                self.released + (window_min - self.released) * self.release_coef
            };
            self.box_sum += self.released - self.held[self.pos];
            self.held[self.pos] = self.released;
            self.box_refresh += 1;
            if self.box_refresh >= 4096 {
                self.box_refresh = 0;
                self.box_sum = self.held.iter().sum();
            }
            let gain = (self.box_sum / l as f64).min(1.0);
            min_gain = min_gain.min(gain);
            let out = (self.pos + 1) % l;
            for (c, s) in frame.iter_mut().enumerate() {
                let delayed = self.delay[c][out];
                self.delay[c][self.pos] = *s;
                let y = if gain >= 1.0 { delayed } else { (delayed as f64 * gain) as f32 };
                *s = y.clamp(-self.ceiling, self.ceiling);
            }
            self.pos = (self.pos + 1) % l;
        }
        self.gr_db = (-20.0 * min_gain.max(1e-6).log10()) as f32;
    }
}
