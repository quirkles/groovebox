//! The click: a short sine blip, higher on the first beat of the bar.

use std::f32::consts::TAU;

pub struct Metronome {
    sample_rate: f32,
    phase: f32,
    freq: f32,
    level: f32,
    fall: f32,
}

impl Metronome {
    pub fn new(sample_rate: f32) -> Self {
        Metronome { sample_rate, phase: 0.0, freq: 1_000.0, level: 0.0, fall: 0.0 }
    }

    pub fn trigger(&mut self, accent: bool) {
        self.freq = if accent { 1_500.0 } else { 1_000.0 };
        self.phase = 0.0;
        self.level = 1.0;
        // Falls by 60 dB over 30 ms.
        self.fall = (-6.907_755 / (0.03 * self.sample_rate)).exp();
    }

    pub fn render(&mut self) -> f32 {
        if self.level < 1e-5 {
            self.level = 0.0;
            return 0.0;
        }
        let out = (TAU * self.phase).sin() * self.level * 0.5;
        self.phase = (self.phase + self.freq / self.sample_rate).fract();
        self.level *= self.fall;
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn click_is_short() {
        let mut m = Metronome::new(48_000.0);
        m.trigger(true);
        let first: Vec<f32> = (0..2_400).map(|_| m.render()).collect();
        let next: Vec<f32> = (0..480).map(|_| m.render()).collect();
        let peak = |s: &[f32]| s.iter().fold(0.0f32, |a, x| a.max(x.abs()));
        assert!(peak(&first) > 0.1);
        assert!(peak(&next) < 0.001);
    }

    #[test]
    fn silent_until_triggered() {
        let mut m = Metronome::new(48_000.0);
        assert!((0..100).all(|_| m.render() == 0.0));
    }
}
