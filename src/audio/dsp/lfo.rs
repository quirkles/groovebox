//! The low-frequency oscillator: a slow wave that turns a knob for you.

use super::osc::Noise;
use crate::project::LfoWave;

/// Rounding slack, so a cycle of exactly N samples wraps on sample N.
const EPS: f64 = 1e-9;

#[derive(Clone, Copy)]
pub struct Lfo {
    /// 0..1, one cycle. f64 so a cycle lands on the sample it should even after many steps.
    phase: f64,
    /// The current sample-and-hold level.
    held: f32,
    noise: Noise,
}

impl Lfo {
    pub fn new(seed: u32) -> Self {
        let mut noise = Noise::new(seed);
        Lfo { phase: 0.0, held: noise.next(), noise }
    }

    /// Back to the start of the cycle, with a new sample-and-hold level.
    pub fn restart(&mut self) {
        self.phase = 0.0;
        self.held = self.noise.next();
    }

    pub fn lock(&mut self, phase: f32) {
        self.phase = (phase as f64).rem_euclid(1.0);
    }

    /// The value at the current phase (−1..=1), then moves on one sample.
    pub fn next(&mut self, wave: LfoWave, hz: f32, sample_rate: f32) -> f32 {
        let p = self.phase;
        let value = match wave {
            LfoWave::Sine => (std::f64::consts::TAU * p).sin() as f32,
            LfoWave::Triangle => (1.0 - 4.0 * ((p + 0.25).fract() - 0.5).abs()) as f32,
            LfoWave::Saw => (2.0 * p - 1.0) as f32,
            LfoWave::Square => if p < 0.5 - EPS { 1.0 } else { -1.0 },
            LfoWave::SampleHold => self.held,
        };
        self.phase += hz.max(0.0) as f64 / sample_rate as f64;
        if self.phase >= 1.0 - EPS {
            self.phase = (self.phase - 1.0).max(0.0).fract();
            self.held = self.noise.next();
        }
        value
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(lfo: &mut Lfo, wave: LfoWave, hz: f32, n: usize) -> Vec<f32> {
        (0..n).map(|_| lfo.next(wave, hz, 1_000.0)).collect()
    }

    #[test]
    fn sine_peaks_a_quarter_in() {
        let v = run(&mut Lfo::new(1), LfoWave::Sine, 1.0, 1_000);
        assert!(v[0].abs() < 1e-6 && v[1] > 0.0, "starts at 0 rising");
        assert!((v[250] - 1.0).abs() < 1e-3);
        assert!((v[750] + 1.0).abs() < 1e-3);
    }

    #[test]
    fn square_is_high_then_low() {
        let v = run(&mut Lfo::new(1), LfoWave::Square, 1.0, 1_000);
        assert!(v[..500].iter().all(|&x| x == 1.0));
        assert!(v[500..].iter().all(|&x| x == -1.0));
    }

    #[test]
    fn saw_rises_and_triangle_peaks_a_quarter_in() {
        let saw = run(&mut Lfo::new(1), LfoWave::Saw, 1.0, 1_000);
        assert!((saw[0] + 1.0).abs() < 1e-3 && (saw[999] - 1.0).abs() < 1e-2);
        assert!(saw.windows(2).all(|w| w[1] > w[0]));
        let tri = run(&mut Lfo::new(1), LfoWave::Triangle, 1.0, 1_000);
        assert!((tri[250] - 1.0).abs() < 1e-3 && (tri[750] + 1.0).abs() < 1e-3);
    }

    #[test]
    fn lock_sets_the_phase() {
        let mut lfo = Lfo::new(1);
        lfo.lock(0.5);
        assert_eq!(lfo.next(LfoWave::Square, 1.0, 1_000.0), -1.0);
    }

    #[test]
    fn restart_goes_back_to_the_start() {
        let mut lfo = Lfo::new(1);
        run(&mut lfo, LfoWave::Square, 1.0, 600);
        assert_eq!(lfo.next(LfoWave::Square, 1.0, 1_000.0), -1.0);
        lfo.restart();
        assert_eq!(lfo.next(LfoWave::Square, 1.0, 1_000.0), 1.0);
    }

    #[test]
    fn sample_and_hold_changes_once_per_cycle() {
        let v = run(&mut Lfo::new(7), LfoWave::SampleHold, 10.0, 500);
        for cycle in v.chunks(100) {
            assert!(cycle.iter().all(|&x| x == cycle[0]), "constant within a cycle");
        }
        let mut levels: Vec<f32> = v.chunks(100).map(|c| c[0]).collect();
        levels.dedup();
        assert!(levels.len() >= 2, "{levels:?}");
        assert!(v.iter().all(|x| (-1.0..=1.0).contains(x)));
    }

    #[test]
    fn every_wave_stays_in_range() {
        for wave in LfoWave::ALL {
            let v = run(&mut Lfo::new(3), wave, 3.7, 5_000);
            assert!(v.iter().all(|x| x.is_finite() && (-1.0..=1.0).contains(x)), "{wave:?}");
        }
    }
}
