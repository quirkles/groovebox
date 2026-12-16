//! ADSR envelope: linear attack, exponential decay and release.

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AdsrParams {
    /// Seconds.
    pub attack: f32,
    pub decay: f32,
    /// Level, 0..=1.
    pub sustain: f32,
    pub release: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Stage {
    #[default]
    Idle,
    Attack,
    Decay,
    Release,
}

#[derive(Clone, Copy, Default)]
pub struct Adsr {
    stage: Stage,
    level: f32,
}

impl Adsr {
    /// Below this the envelope counts as finished.
    const SILENT: f32 = 1e-4;

    pub fn gate_on(&mut self) {
        self.stage = Stage::Attack;
    }

    pub fn gate_off(&mut self) {
        if self.stage != Stage::Idle {
            self.stage = Stage::Release;
        }
    }

    pub fn next(&mut self, p: &AdsrParams, sample_rate: f32) -> f32 {
        match self.stage {
            Stage::Idle => self.level = 0.0,
            Stage::Attack => {
                let samples = p.attack * sample_rate;
                self.level = if samples <= 1.0 { 1.0 } else { self.level + 1.0 / samples };
                if self.level >= 1.0 {
                    self.level = 1.0;
                    self.stage = Stage::Decay;
                }
            }
            Stage::Decay => {
                let sustain = p.sustain.clamp(0.0, 1.0);
                self.level = sustain + (self.level - sustain) * fall(p.decay, sample_rate);
            }
            Stage::Release => {
                self.level *= fall(p.release, sample_rate);
                if self.level < Self::SILENT {
                    self.level = 0.0;
                    self.stage = Stage::Idle;
                }
            }
        }
        self.level
    }

    pub fn is_idle(&self) -> bool {
        self.stage == Stage::Idle
    }

    pub fn level(&self) -> f32 {
        self.level
    }
}

/// Per-sample multiplier that falls by 60 dB over `seconds`.
fn fall(seconds: f32, sample_rate: f32) -> f32 {
    let samples = seconds * sample_rate;
    if samples <= 1.0 { 0.0 } else { (-6.907_755 / samples).exp() }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: f32 = 48_000.0;
    const P: AdsrParams = AdsrParams { attack: 0.01, decay: 0.1, sustain: 0.7, release: 0.1 };

    fn run(env: &mut Adsr, n: usize) -> f32 {
        let mut last = 0.0;
        for _ in 0..n {
            last = env.next(&P, SR);
        }
        last
    }

    #[test]
    fn attack_reaches_peak_on_time() {
        let mut env = Adsr::default();
        env.gate_on();
        assert!(run(&mut env, 240) <= 0.6);
        assert!(run(&mut env, 240) >= 0.99);
    }

    #[test]
    fn release_reaches_idle() {
        let mut env = Adsr::default();
        env.gate_on();
        run(&mut env, 9_600);
        env.gate_off();
        run(&mut env, 24_000);
        assert!(env.is_idle());
        assert_eq!(env.level(), 0.0);
    }

    #[test]
    fn retrigger_does_not_jump() {
        let mut env = Adsr::default();
        env.gate_on();
        run(&mut env, 9_600);
        env.gate_off();
        while env.level() > 0.3 {
            env.next(&P, SR);
        }
        env.gate_on();
        let mut prev = env.level();
        for _ in 0..10 {
            let now = env.next(&P, SR);
            assert!((now - prev).abs() < 0.05);
            prev = now;
        }
    }

    #[test]
    fn sustains_while_held() {
        let mut env = Adsr::default();
        env.gate_on();
        assert!((run(&mut env, 48_000) - 0.7).abs() < 0.01);
    }
}
