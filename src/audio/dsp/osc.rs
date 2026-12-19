//! Oscillators and noise.

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Wave {
    Sine,
    Triangle,
    Saw,
    Square,
    /// A square whose high part lasts `pulse_width` of the cycle.
    Pulse,
}

#[derive(Clone, Copy, Default)]
pub struct Osc {
    phase: f32,
}

impl Osc {
    /// The next sample. Saw and square are band-limited with PolyBLEP so they don't alias harshly.
    pub fn next(&mut self, wave: Wave, freq: f32, sample_rate: f32) -> f32 {
        self.next_with_width(wave, freq, 0.5, sample_rate)
    }

    /// As `next`, with the share of the cycle a pulse wave spends high (0.05..=0.95).
    pub fn next_with_width(&mut self, wave: Wave, freq: f32, pulse_width: f32, sample_rate: f32) -> f32 {
        let dt = (freq / sample_rate).clamp(0.0, 0.5);
        let t = self.phase;
        let out = match wave {
            Wave::Sine => (std::f32::consts::TAU * t).sin(),
            Wave::Triangle => 4.0 * (t - 0.5).abs() - 1.0,
            Wave::Saw => 2.0 * t - 1.0 - poly_blep(t, dt),
            Wave::Square => {
                let naive = if t < 0.5 { 1.0 } else { -1.0 };
                naive + poly_blep(t, dt) - poly_blep((t + 0.5).fract(), dt)
            }
            Wave::Pulse => {
                let w = pulse_width.clamp(0.05, 0.95);
                let naive = if t < w { 1.0 } else { -1.0 };
                // Less the wave's average, so a narrow pulse doesn't push the speaker to one side.
                naive + poly_blep(t, dt) - poly_blep((t + 1.0 - w).fract(), dt) - (2.0 * w - 1.0)
            }
        };
        self.phase += dt;
        if self.phase >= 1.0 {
            self.phase -= 1.0;
        }
        out
    }

    /// Where in its cycle the oscillator is, 0..1.
    pub fn phase(&self) -> f32 {
        self.phase
    }

    /// Moves the oscillator to `phase` in its cycle (wrapped into 0..1).
    pub fn set_phase(&mut self, phase: f32) {
        self.phase = phase.rem_euclid(1.0);
    }

    pub fn reset(&mut self) {
        self.phase = 0.0;
    }
}

/// A wave's value at `phase` (0..1) with no smoothing: where the oscillator jumps from when it
/// is restarted mid-cycle (hard sync).
pub fn raw_value(wave: Wave, phase: f32, pulse_width: f32) -> f32 {
    match wave {
        Wave::Sine => (std::f32::consts::TAU * phase).sin(),
        Wave::Triangle => 4.0 * (phase - 0.5).abs() - 1.0,
        Wave::Saw => 2.0 * phase - 1.0,
        Wave::Square => {
            if phase < 0.5 {
                1.0
            } else {
                -1.0
            }
        }
        Wave::Pulse => {
            let w = pulse_width.clamp(0.05, 0.95);
            (if phase < w { 1.0 } else { -1.0 }) - (2.0 * w - 1.0)
        }
    }
}

/// White noise from a xorshift generator: cheap and allocation-free.
#[derive(Clone, Copy)]
pub struct Noise {
    state: u32,
}

impl Noise {
    pub fn new(seed: u32) -> Self {
        Noise { state: seed.max(1) }
    }

    pub fn next(&mut self) -> f32 {
        let mut x = self.state;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.state = x;
        (x as f64 / u32::MAX as f64 * 2.0 - 1.0) as f32
    }
}

/// Smooths the jump in a saw or square wave over one sample either side of it.
fn poly_blep(t: f32, dt: f32) -> f32 {
    if dt <= 0.0 {
        0.0
    } else if t < dt {
        let t = t / dt;
        t + t - t * t - 1.0
    } else if t > 1.0 - dt {
        let t = (t - 1.0) / dt;
        t * t + t + t + 1.0
    } else {
        0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: f32 = 48_000.0;

    fn render(wave: Wave, freq: f32, n: usize) -> Vec<f32> {
        let mut osc = Osc::default();
        (0..n).map(|_| osc.next(wave, freq, SR)).collect()
    }

    #[test]
    fn sine_440_has_880_zero_crossings_per_second() {
        let s = render(Wave::Sine, 440.0, 48_000);
        let crossings = s.windows(2).filter(|w| (w[0] < 0.0) != (w[1] < 0.0)).count();
        assert!((878..=882).contains(&crossings), "{crossings}");
    }

    #[test]
    fn saw_and_square_stay_bounded() {
        for wave in [Wave::Saw, Wave::Square, Wave::Triangle] {
            let max_abs = render(wave, 2_000.0, 48_000).iter().fold(0.0f32, |m, x| m.max(x.abs()));
            assert!(max_abs <= 1.2, "{wave:?} {max_abs}");
            assert!(max_abs >= 0.5, "{wave:?} {max_abs}");
        }
    }

    #[test]
    fn noise_is_bounded_and_centred() {
        let mut noise = Noise::new(1);
        let s: Vec<f32> = (0..48_000).map(|_| noise.next()).collect();
        let max_abs = s.iter().fold(0.0f32, |m, x| m.max(x.abs()));
        let mean = s.iter().sum::<f32>() / s.len() as f32;
        assert!(max_abs <= 1.0 && max_abs > 0.9);
        assert!(mean.abs() < 0.02, "{mean}");
    }

    #[test]
    fn pulse_width_sets_the_share_of_the_cycle_spent_high() {
        let mut osc = Osc::default();
        let s: Vec<f32> = (0..48_000).map(|_| osc.next_with_width(Wave::Pulse, 100.0, 0.25, 48_000.0)).collect();
        let high = s.iter().filter(|x| **x > 0.0).count() as f32 / s.len() as f32;
        assert!((high - 0.25).abs() < 0.02, "{high}");
    }
}
