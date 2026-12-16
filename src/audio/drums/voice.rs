//! One drum sound being played.

use std::f32::consts::TAU;

use super::kits::{DrumKind, DrumSound};
use crate::audio::dsp::filter::Svf;
use crate::audio::dsp::osc::{Noise, Osc, Wave};

const SILENT: f32 = 1e-4;
/// The clap's three quick hits fill the first 30 ms; its tail starts after.
const CLAP_BURSTS_MS: f32 = 30.0;

#[derive(Clone, Copy)]
pub(super) struct DrumVoice {
    kind: DrumKind,
    sound: DrumSound,
    tune: f32,
    phase: f32,
    samples: u32,
    level: f32,
    fall: f32,
    velocity: f32,
    active: bool,
    noise: Noise,
    filter: Svf,
    bell_a: Osc,
    bell_b: Osc,
}

/// Per-sample multiplier that falls by 60 dB over `seconds`.
fn fall(seconds: f32, sample_rate: f32) -> f32 {
    (-6.907_755 / (seconds.max(0.001) * sample_rate)).exp()
}

impl DrumVoice {
    pub fn new(kind: DrumKind, seed: u32) -> Self {
        DrumVoice {
            kind,
            sound: DrumSound { tune_hz: 100.0, decay: 0.1, tone: 0.0, noise: 0.0, drive: 0.0 },
            tune: 1.0,
            phase: 0.0,
            samples: 0,
            level: 0.0,
            fall: 0.0,
            velocity: 0.0,
            active: false,
            noise: Noise::new(seed),
            filter: Svf::default(),
            bell_a: Osc::default(),
            bell_b: Osc::default(),
        }
    }

    pub fn trigger(&mut self, sound: &DrumSound, velocity: f32, tune: f32, decay: f32, sample_rate: f32) {
        self.sound = *sound;
        self.tune = tune;
        self.phase = 0.0;
        self.samples = 0;
        self.level = 1.0;
        self.fall = fall(sound.decay * decay, sample_rate);
        self.velocity = velocity;
        self.active = true;
    }

    /// Fades out within about 5 ms.
    pub fn choke(&mut self, sample_rate: f32) {
        if self.active {
            self.fall = self.fall.min(fall(0.005, sample_rate));
        }
    }

    pub fn level(&self) -> f32 {
        if self.active { self.level * self.velocity } else { 0.0 }
    }

    pub fn render(&mut self, sample_rate: f32) -> f32 {
        if !self.active {
            return 0.0;
        }
        let t = self.samples as f32 / sample_rate;
        let snd = self.sound;
        let base = snd.tune_hz * self.tune;
        let raw = match self.kind {
            DrumKind::Kick | DrumKind::LowTom | DrumKind::HighTom => {
                let drop_time = if self.kind == DrumKind::Kick { 0.035 } else { 0.06 };
                let freq = base * (1.0 + snd.tone * (-t / drop_time).exp());
                self.phase = (self.phase + freq / sample_rate).fract();
                let click = self.noise.next() * snd.noise * (-t / 0.003).exp();
                (TAU * self.phase).sin() + click
            }
            DrumKind::Snare => {
                let freq = base * (1.0 + 0.5 * (-t / 0.01).exp());
                self.phase = (self.phase + freq / sample_rate).fract();
                let body = (TAU * self.phase).sin() * (-t / (snd.decay * 0.25).max(0.01)).exp();
                let hiss = self.filter.process(self.noise.next(), 1_500.0 + snd.noise * 3_000.0, 0.7, sample_rate).high;
                snd.tone * body + (1.0 - snd.tone) * hiss * 1.4
            }
            DrumKind::Clap => {
                let ms = t * 1_000.0;
                let shape = if ms < CLAP_BURSTS_MS { (-(ms % 10.0) / 2.5).exp() } else { 1.0 };
                let band = self.filter.process(self.noise.next(), base, 1.5, sample_rate).band;
                band * shape * 2.0
            }
            DrumKind::ClosedHat | DrumKind::OpenHat => {
                // The closed hat is over quickly, so it gets a little more level to sound as present.
                let gain = if self.kind == DrumKind::ClosedHat { 0.95 } else { 0.8 };
                self.filter.process(self.noise.next(), base, 0.9, sample_rate).high * gain
            }
            DrumKind::Cowbell => {
                let a = self.bell_a.next(Wave::Square, base, sample_rate);
                let b = self.bell_b.next(Wave::Square, base * 1.48, sample_rate);
                // The band-pass output peaks at Q (2.0) times the input, hence the small gain.
                self.filter.process((a + b) * 0.5, base * 1.5, 2.0, sample_rate).band * 0.75
            }
        };
        let shaped = if snd.drive > 0.0 { (raw * (1.0 + 3.0 * snd.drive)).tanh() } else { raw };
        let out = shaped * self.level * self.velocity * 0.9;
        let in_clap_bursts = self.kind == DrumKind::Clap && t * 1_000.0 < CLAP_BURSTS_MS;
        if !in_clap_bursts {
            self.level *= self.fall;
            if self.level < SILENT {
                self.active = false;
            }
        }
        self.samples = self.samples.saturating_add(1);
        out
    }
}
