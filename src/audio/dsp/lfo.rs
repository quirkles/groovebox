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

    /// Jumps to `phase`. Landing just past a cycle boundary the LFO hadn't reached yet starts the
    /// new cycle (a new sample-and-hold level); landing just short of one it already crossed stays put.
    pub fn lock(&mut self, phase: f32) {
        let new = (phase as f64).rem_euclid(1.0);
        if self.phase < 0.01 && new > 0.99 {
            return;
        }
        if new < self.phase - 0.5 {
            self.held = self.noise.next();
        }
        self.phase = new;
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

    #[test]
    fn synced_sample_and_hold_changes_every_cycle() {
        // As in the engine: 48 kHz, a lock at the start of every 128-sample block, a 1/8 note at 120 bpm.
        let (sr, hz) = (48_000.0f32, 4.0f32);
        let mut lfo = Lfo::new(11);
        let mut per_cycle: Vec<f32> = vec![];
        for n in 0..(400.0 * sr / hz) as usize {
            let cycles = n as f64 * hz as f64 / sr as f64;
            if n % 128 == 0 {
                lfo.lock(cycles.fract() as f32);
            }
            let v = lfo.next(LfoWave::SampleHold, hz, sr);
            if cycles.fract() > 0.5 && per_cycle.len() == cycles as usize {
                per_cycle.push(v);
            }
        }
        let repeats = per_cycle.windows(2).filter(|w| w[0] == w[1]).count();
        assert_eq!(repeats, 0, "{repeats} of {} cycles kept the previous level", per_cycle.len());
    }
}
