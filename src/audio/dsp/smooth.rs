//! A one-pole smoother, so a knob jump becomes a short glide instead of a click.

#[derive(Clone, Copy, Debug)]
pub struct Smoothed {
    current: f32,
    target: f32,
    coeff: f32,
}

impl Smoothed {
    /// Moves about 63% of the way in `time_s`, and lands exactly on the target after about nine times that.
    pub fn new(value: f32, time_s: f32, sample_rate: f32) -> Self {
        let samples = time_s * sample_rate;
        let coeff = if samples > 0.0 { 1.0 - (-1.0 / samples).exp() } else { 1.0 };
        Smoothed { current: value, target: value, coeff }
    }

    pub fn set(&mut self, target: f32) {
        self.target = target;
    }

    pub fn next(&mut self) -> f32 {
        if self.current != self.target {
            let next = self.current + (self.target - self.current) * self.coeff;
            // Within 1e-4 of the way there (−80 dB for a knob), or too close for f32 to move: land on it.
            let close = (self.target - next).abs() <= 1e-4 * self.target.abs().max(1.0);
            self.current = if close || next == self.current { self.target } else { next };
        }
        self.current
    }

    pub fn target(&self) -> f32 {
        self.target
    }

    /// Where it is now, without moving it.
    pub fn value(&self) -> f32 {
        self.current
    }

    /// It has reached its target, so `next` would return the same value again.
    pub fn settled(&self) -> bool {
        self.current == self.target
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smoothed_starts_at_its_value() {
        let mut s = Smoothed::new(0.3, 0.01, 48_000.0);
        for _ in 0..100 {
            assert_eq!(s.next(), 0.3);
        }
    }

    #[test]
    fn smoothed_moves_gradually() {
        let mut s = Smoothed::new(0.0, 0.01, 48_000.0);
        s.set(1.0);
        assert_eq!(s.target(), 1.0);
        let first = s.next();
        assert!(first > 0.0 && first < 0.1, "{first}");
    }

    #[test]
    fn smoothed_settles_exactly() {
        let mut s = Smoothed::new(0.0, 0.01, 48_000.0);
        s.set(1.0);
        for _ in 0..48_000 {
            s.next();
        }
        assert_eq!(s.next(), 1.0);
    }
}
