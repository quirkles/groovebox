//! The insert effect: one effect on a track's own signal (distortion, bit crush, phaser,
//! flanger or chorus), with three knobs whose meaning depends on the type, and a dry/wet mix.

use std::f32::consts::{PI, TAU};

use super::delay_line::DelayLine;
use super::filter::Svf;
use super::smooth::Smoothed;
use crate::project::InsertType;

/// Knob and mix moves glide over about this long.
const SMOOTH_S: f32 = 0.01;
/// Changing type fades the effect out and back in over this long each way.
const FADE_S: f32 = 0.005;
/// The longest delay any type needs (chorus at full depth), with room to spare.
const MAX_DELAY_S: f32 = 0.03;
const PHASER_STAGES: usize = 4;
/// Crush steps are measured against a typical track level, so even 1 bit keeps a note audible.
const CRUSH_REF: f32 = 0.25;
/// Below this a signal counts as silence and stays silent through Crush.
const CRUSH_GATE: f32 = 1e-5;
/// Drive past this is pushed harder without being turned down further, so more drive never gets quieter.
const MAX_MAKEUP_GAIN: f32 = 8.0;

pub struct Insert {
    sample_rate: f32,
    /// The type running now, and the one asked for. They differ while fading out to switch.
    kind: InsertType,
    wanted: InsertType,
    wanted_knobs: [f32; 3],
    /// How much of the effect is let through, 0..=1, for switching type without a click.
    fade: f32,
    fade_step: f32,
    knobs: [Smoothed; 3],
    mix: Smoothed,
    tone: Svf,
    /// Removes the offset Fuzz's lopsided clipping adds.
    dc_in: f32,
    dc_out: f32,
    crush_clock: f32,
    crush_held: f32,
    line: DelayLine,
    lfo_phase: f32,
    allpass: [(f32, f32); PHASER_STAGES],
    feedback: f32,
}

impl Insert {
    pub fn new(sample_rate: f32) -> Self {
        let off = InsertType::Off.default_knobs();
        Insert {
            sample_rate,
            kind: InsertType::Off,
            wanted: InsertType::Off,
            wanted_knobs: off,
            fade: 0.0,
            fade_step: 1.0 / (FADE_S * sample_rate),
            knobs: off.map(|k| Smoothed::new(k, SMOOTH_S, sample_rate)),
            mix: Smoothed::new(1.0, SMOOTH_S, sample_rate),
            tone: Svf::default(),
            dc_in: 0.0,
            dc_out: 0.0,
            crush_clock: 1.0,
            crush_held: 0.0,
            line: DelayLine::new((MAX_DELAY_S * sample_rate) as usize + 4),
            lfo_phase: 0.0,
            allpass: [(0.0, 0.0); PHASER_STAGES],
            feedback: 0.0,
        }
    }

    pub fn set(&mut self, kind: InsertType, knobs: [f32; 3], mix: f32) {
        self.mix.set(mix);
        self.wanted = kind;
        self.wanted_knobs = knobs;
        if kind == self.kind {
            for (s, k) in self.knobs.iter_mut().zip(knobs) {
                s.set(k);
            }
        }
    }

    pub fn process(&mut self, x: f32) -> f32 {
        if self.kind == InsertType::Off && self.wanted == InsertType::Off {
            return x;
        }
        if self.wanted != self.kind {
            self.fade = (self.fade - self.fade_step).max(0.0);
            if self.fade == 0.0 {
                self.switch();
            }
        } else {
            self.fade = (self.fade + self.fade_step).min(1.0);
        }
        let k = [self.knobs[0].next(), self.knobs[1].next(), self.knobs[2].next()];
        let mix = self.mix.next();
        if self.kind == InsertType::Off {
            return x;
        }
        let wet = self.effect(x, k);
        let w = mix * self.fade;
        // Written so w = 0 gives x and w = 1 gives wet, exactly.
        x * (1.0 - w) + wet * w
    }

    /// Starts the wanted type from a clean state, at its own knob settings.
    fn switch(&mut self) {
        self.kind = self.wanted;
        self.knobs = self.wanted_knobs.map(|k| Smoothed::new(k, SMOOTH_S, self.sample_rate));
        self.tone = Svf::default();
        (self.dc_in, self.dc_out) = (0.0, 0.0);
        (self.crush_clock, self.crush_held) = (1.0, 0.0);
        self.line.clear();
        self.lfo_phase = 0.0;
        self.allpass = [(0.0, 0.0); PHASER_STAGES];
        self.feedback = 0.0;
    }

    fn effect(&mut self, x: f32, [a, b, c]: [f32; 3]) -> f32 {
        let sr = self.sample_rate;
        match self.kind {
            InsertType::Off => x,
            InsertType::Soft | InsertType::Hard | InsertType::Fold | InsertType::Fuzz => {
                // A: drive ×1 to ×50. Up to about ×8 the result is turned back down, so Level 0.5 sits
                // near the dry level; beyond that more drive just means more grit.
                let gain = 50.0f32.powf(a);
                let y = x * gain;
                let shaped = match self.kind {
                    InsertType::Soft => y.tanh(),
                    InsertType::Hard => y.clamp(-1.0, 1.0),
                    InsertType::Fold => (y * PI / 2.0).sin(),
                    _ => self.fuzz(y),
                };
                // B: tone, a low-pass from about 800 Hz (dark) to 18 kHz (bright).
                let cutoff = 800.0 * (18_000.0f32 / 800.0).powf(b);
                let toned = self.tone.process(shaped, cutoff, 0.707, sr).low;
                // C: level ×0.5 to ×2.
                toned / gain.min(MAX_MAKEUP_GAIN).sqrt() * 2.0f32.powf(2.0 * c - 1.0)
            }
            InsertType::Crush => {
                // A: bits, 16 down to 1. Steps sit either side of zero (1 bit: two levels), sized
                // against a typical track level; silence is gated so it stays silent.
                let bits = 16.0 - 15.0 * a;
                let levels = 2.0f32.powf(bits - 1.0);
                let crush = |x: f32| {
                    if x.abs() < CRUSH_GATE { 0.0 } else { ((x / CRUSH_REF * levels).floor() + 0.5) / levels * CRUSH_REF }
                };
                // B: sample rate, 44.1 kHz down to 689 Hz.
                let rate = (44_100.0 * 64.0f32.powf(-b)).min(sr);
                self.crush_clock += rate / sr;
                if self.crush_clock >= 1.0 {
                    self.crush_clock -= 1.0;
                    self.crush_held = crush(x);
                }
                // C: low-pass, from about 1 kHz up to open at the top.
                if c >= 0.99 {
                    self.crush_held
                } else {
                    self.tone.process(self.crush_held, 1_000.0 * 20.0f32.powf(c), 0.707, sr).low
                }
            }
            InsertType::Phaser | InsertType::Flanger | InsertType::Chorus => {
                // A: rate 0.05 to 5 Hz. B: depth. C: feedback.
                let lfo = 0.5 + 0.5 * (TAU * self.lfo_phase).sin();
                self.lfo_phase = (self.lfo_phase + 0.05 * 100.0f32.powf(a) / sr).fract();
                let moved = match self.kind {
                    InsertType::Phaser => self.phaser(x, lfo * b, 0.85 * c),
                    InsertType::Flanger => self.comb(x, (0.3 + 4.7 * b * lfo) * 0.001 * sr, 0.85 * c),
                    _ => self.comb(x, (16.5 + 8.5 * b * (2.0 * lfo - 1.0)) * 0.001 * sr, 0.5 * c),
                };
                // The effect comes from adding the moved copy to the original.
                0.5 * (x + moved)
            }
        }
    }

    /// High-gain clipping that treats the two halves of the wave differently.
    fn fuzz(&mut self, y: f32) -> f32 {
        let s = 3.0 * y;
        let clipped = if s > 0.0 { s.tanh() } else { 0.7 * (0.6 * s).tanh() };
        // One-pole DC blocker at about 10 Hz.
        let out = clipped - self.dc_in + 0.9986 * self.dc_out;
        self.dc_in = clipped;
        self.dc_out = out;
        out
    }

    fn comb(&mut self, x: f32, delay_samples: f32, feedback: f32) -> f32 {
        let delayed = self.line.read(delay_samples);
        self.line.write(x + delayed * feedback);
        delayed
    }

    /// Four all-pass stages swept between 200 Hz and 4 kHz.
    fn phaser(&mut self, x: f32, sweep: f32, feedback: f32) -> f32 {
        let hz = 200.0 * 20.0f32.powf(sweep);
        let t = (PI * hz / self.sample_rate).tan();
        let coeff = (t - 1.0) / (t + 1.0);
        let mut s = x + self.feedback * feedback;
        for (x1, y1) in &mut self.allpass {
            let y = coeff * s + *x1 - coeff * *y1;
            (*x1, *y1) = (s, y);
            s = y;
        }
        self.feedback = s;
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::dsp::osc::Noise;
    use crate::audio::test_util::{brightness, peak, rms};
    use InsertType::*;

    const SR: f32 = 44_100.0;
    const DISTORTIONS: [InsertType; 4] = [Soft, Hard, Fold, Fuzz];

    fn sine(hz: f32, amp: f32, secs: f32) -> Vec<f32> {
        (0..(secs * SR) as usize).map(|i| amp * (std::f32::consts::TAU * hz * i as f32 / SR).sin()).collect()
    }

    fn noise(secs: f32) -> Vec<f32> {
        let mut n = Noise::new(99);
        (0..(secs * SR) as usize).map(|_| n.next() * 0.5).collect()
    }

    /// A full-scale saw with noise on top, kept within ±1.
    fn harsh(secs: f32) -> Vec<f32> {
        let mut n = Noise::new(5);
        (0..(secs * SR) as usize).map(|i| ((i as f32 * 110.0 / SR).fract() * 2.0 - 1.0 + 0.5 * n.next()).clamp(-1.0, 1.0)).collect()
    }

    /// An insert set up and given 0.1 s to settle.
    fn settled(kind: InsertType, knobs: [f32; 3], mix: f32) -> Insert {
        let mut fx = Insert::new(SR);
        fx.set(kind, knobs, mix);
        for _ in 0..(0.1 * SR) as usize {
            fx.process(0.0);
        }
        fx
    }

    fn through(fx: &mut Insert, input: &[f32]) -> Vec<f32> {
        input.iter().map(|&x| fx.process(x)).collect()
    }

    fn max_step(s: &[f32]) -> f32 {
        s.windows(2).fold(0.0f32, |m, w| m.max((w[1] - w[0]).abs()))
    }

    #[test]
    fn off_is_bit_identical() {
        let input = noise(0.2);
        let mut fx = Insert::new(SR);
        fx.set(Off, [1.0; 3], 1.0);
        assert_eq!(through(&mut fx, &input), input);
    }

    #[test]
    fn mix_zero_is_dry() {
        let input = noise(0.2);
        for kind in InsertType::ALL {
            let mut fx = settled(kind, kind.default_knobs(), 0.0);
            assert_eq!(through(&mut fx, &input), input, "{kind:?}");
        }
    }

    #[test]
    fn every_type_is_finite_and_bounded() {
        let input = harsh(1.0);
        for kind in InsertType::ALL.into_iter().skip(1) {
            for corner in 0..8 {
                let knobs = [0, 1, 2].map(|b| if corner & (1 << b) != 0 { 1.0 } else { 0.0 });
                for mix in [0.5, 1.0] {
                    let out = through(&mut settled(kind, knobs, mix), &input);
                    assert!(out.iter().all(|x| x.is_finite()), "{kind:?} {knobs:?} {mix}");
                    assert!(peak(&out) <= 4.0, "{kind:?} {knobs:?} {mix}: {}", peak(&out));
                }
            }
        }
    }

    #[test]
    fn drive_adds_harmonics() {
        let input = sine(220.0, 0.3, 0.3);
        for kind in DISTORTIONS {
            let b = |drive| brightness(&through(&mut settled(kind, [drive, 0.5, 0.5], 1.0), &input)[2_000..]);
            assert!(b(1.0) > b(0.0), "{kind:?}: {} vs {}", b(1.0), b(0.0));
        }
    }

    #[test]
    fn distortion_centre_is_about_dry_loudness() {
        let input = sine(220.0, 0.3, 0.3);
        for kind in DISTORTIONS {
            let out = through(&mut settled(kind, [0.5; 3], 1.0), &input);
            let ratio = rms(&out[2_000..]) / rms(&input[2_000..]);
            assert!((0.5..=2.0).contains(&ratio), "{kind:?}: {ratio}");
        }
    }

    #[test]
    fn crush_one_bit_is_two_levels_for_a_normal_note() {
        let out = through(&mut settled(Crush, [1.0, 0.0, 1.0], 1.0), &sine(220.0, 0.2, 0.2));
        let mut levels: Vec<f32> = out.iter().copied().filter(|&x| x != 0.0).collect();
        levels.sort_by(f32::total_cmp);
        levels.dedup();
        assert_eq!(levels.len(), 2, "{levels:?}");
    }

    #[test]
    fn crush_full_bits_keeps_quiet_notes_audible() {
        let input = sine(220.0, 0.15, 0.3);
        let out = through(&mut settled(Crush, [1.0, 0.0, 1.0], 1.0), &input);
        let ratio = rms(&out) / rms(&input);
        assert!((0.5..=2.5).contains(&ratio), "{ratio}");
    }

    #[test]
    fn crush_keeps_silence_silent() {
        let out = through(&mut settled(Crush, [1.0, 0.5, 1.0], 1.0), &[0.0; 4_410]);
        assert!(out.iter().all(|&x| x == 0.0));
    }

    #[test]
    fn more_drive_is_not_quieter() {
        let input = sine(110.0, 0.3, 0.3);
        for kind in DISTORTIONS {
            let level = |drive| rms(&through(&mut settled(kind, [drive, 0.5, 0.5], 1.0), &input)[2_000..]);
            let (half, full) = (level(0.5), level(1.0));
            assert!(full >= 0.7 * half, "{kind:?}: {half} at half drive, {full} at full");
        }
    }

    #[test]
    fn crush_rate_holds_samples() {
        let out = through(&mut settled(Crush, [0.0, 1.0, 1.0], 1.0), &noise(1.0));
        let changes = out.windows(2).filter(|w| w[0] != w[1]).count();
        assert!((600..=700).contains(&changes), "{changes}");
    }

    #[test]
    fn type_change_crossfades() {
        let input = sine(50.0, 0.3, 0.2);
        let mut fx = settled(Soft, [0.5; 3], 1.0);
        let switch = (0.1 * SR) as usize;
        let mut out = through(&mut fx, &input[..switch]);
        fx.set(Fuzz, [0.5; 3], 1.0);
        out.extend(through(&mut fx, &input[switch..]));
        let around = &out[switch - 441..switch + 441];
        assert!(max_step(around) <= 0.05, "{}", max_step(around));
    }

    #[test]
    fn knob_moves_are_smoothed() {
        let input = sine(50.0, 0.3, 0.2);
        let mut fx = settled(Soft, [0.0, 0.5, 0.5], 1.0);
        let jump = (0.1 * SR) as usize;
        let mut out = through(&mut fx, &input[..jump]);
        fx.set(Soft, [1.0, 0.5, 0.5], 1.0);
        out.extend(through(&mut fx, &input[jump..]));
        assert!(max_step(&out[100..]) <= 0.05, "{}", max_step(&out[100..]));
    }

    #[test]
    fn modulation_types_change_the_sound() {
        let input = noise(0.5);
        for kind in [Phaser, Flanger, Chorus] {
            let out = through(&mut settled(kind, kind.default_knobs(), 1.0), &input);
            let diff: Vec<f32> = out.iter().zip(&input).map(|(y, x)| y - x).collect();
            assert!(rms(&diff) > 0.05 * rms(&input), "{kind:?}");
        }
    }
}
