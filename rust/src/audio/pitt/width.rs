//! Mid/side stereo width: only the side signal is scaled, the centre never
//! changes. 100% is untouched (skipped entirely), 0% is mono.
pub struct StereoWidth {
    width: f32,
    delta: bool,
}

impl StereoWidth {
    pub fn new() -> Self {
        Self { width: 1.0, delta: false }
    }
    pub fn set(&mut self, width_percent: f32, delta: bool) {
        self.width = width_percent.clamp(0.0, 200.0) / 100.0;
        self.delta = delta;
    }
    pub fn is_identity(&self) -> bool {
        self.width == 1.0 && !self.delta
    }
    pub fn process(&mut self, buf: &mut [f32], channels: usize) {
        if channels != 2 || self.is_identity() {
            return;
        }
        let w = self.width;
        let same = if self.delta { (w - 1.0) / 2.0 } else { (1.0 + w) / 2.0 };
        let cross = (1.0 - w) / 2.0;
        for frame in buf.chunks_exact_mut(2) {
            let (l, r) = (frame[0], frame[1]);
            frame[0] = same * l + cross * r;
            frame[1] = cross * l + same * r;
        }
    }
}

impl Default for StereoWidth {
    fn default() -> Self {
        Self::new()
    }
}
