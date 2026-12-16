//! The global stereo chorus every track can send to: two slowly moving delay taps, one per side.

use std::f32::consts::TAU;

use super::delay_line::DelayLine;

const RATE_HZ: f32 = 0.8;
const CENTRE_S: f32 = 0.012;
const DEPTH_S: f32 = 0.003;

pub struct StereoChorus {
    line: DelayLine,
    phase: f32,
    sample_rate: f32,
}

impl StereoChorus {
    pub fn new(sample_rate: f32) -> Self {
        let max = ((CENTRE_S + DEPTH_S) * sample_rate) as usize + 4;
        StereoChorus { line: DelayLine::new(max), phase: 0.0, sample_rate }
    }

    /// Mono in, the chorused copy out on each side (no dry signal).
    pub fn process(&mut self, x: f32) -> (f32, f32) {
        let angle = TAU * self.phase;
        self.phase = (self.phase + RATE_HZ / self.sample_rate).fract();
        let (centre, depth) = (CENTRE_S * self.sample_rate, DEPTH_S * self.sample_rate);
        // The two sides move a quarter cycle apart, which is what makes it wide.
        let l = self.line.read(centre + depth * angle.sin());
        let r = self.line.read(centre + depth * angle.cos());
        self.line.write(x);
        (l, r)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sides_differ_and_stay_bounded() {
        let mut c = StereoChorus::new(48_000.0);
        let out: Vec<(f32, f32)> = (0..48_000).map(|i| c.process((i as f32 * 0.05).sin())).collect();
        assert!(out.iter().any(|(l, r)| (l - r).abs() > 1e-3));
        assert!(out.iter().all(|(l, r)| l.abs() <= 1.0 && r.abs() <= 1.0));
    }
}
