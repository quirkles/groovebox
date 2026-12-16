//! The analog engine's oscillators: up to seven detuned copies of the oscillator pair, spread
//! across left and right.

use std::f32::consts::{FRAC_PI_4, SQRT_2};

use super::presets::Analog;
use crate::audio::dsp::osc::{Noise, Osc};

pub(super) const MAX_UNISON: usize = 7;

#[derive(Clone, Copy, Default)]
pub(super) struct UnisonBank {
    osc1: [Osc; MAX_UNISON],
    osc2: [Osc; MAX_UNISON],
    /// Each copy's pitch multiplier and (left, right) gains, for `layout_for`.
    ratios: [f32; MAX_UNISON],
    gains: [(f32, f32); MAX_UNISON],
    /// The (copies, detune, width) the ratios and gains were worked out for.
    layout_for: Option<(usize, f32, f32)>,
}

impl UnisonBank {
    /// A bank whose spare copies (all but the first) already sit at random places in their cycles.
    /// A note held while its sound switches to more copies brings those copies in without a fresh
    /// scatter; at one shared starting phase they would add up in step, several times too loud.
    pub fn new(seed: u32) -> Self {
        let mut bank = UnisonBank::default();
        let mut noise = Noise::new(seed);
        for osc in bank.osc1[1..].iter_mut().chain(bank.osc2[1..].iter_mut()) {
            osc.set_phase(0.5 * (noise.next() + 1.0));
        }
        bank
    }

    /// Starts the first copy's oscillator pair from the top of its cycle.
    pub fn sync(&mut self) {
        self.osc1[0].reset();
        self.osc2[0].reset();
    }

    /// Gives every copy a random place in its cycle, so the copies don't start in step.
    pub fn scatter(&mut self, noise: &mut Noise) {
        for osc in self.osc1.iter_mut().chain(self.osc2.iter_mut()) {
            osc.set_phase(0.5 * (noise.next() + 1.0));
        }
    }

    /// One (left, right) sample of the oscillator pairs. The voice adds the sub and noise.
    pub fn render(&mut self, a: &Analog, freq: f32, sample_rate: f32) -> (f32, f32) {
        let top = 0.45 * sample_rate;
        let ratio = 2.0f32.powf((a.osc2_semitones + a.osc2_detune_cents / 100.0) / 12.0);
        let mix = a.osc_mix;
        let copies = (a.unison as usize).clamp(1, MAX_UNISON);
        if copies == 1 {
            let x = self.osc1[0].next_with_width(a.osc1, freq, a.pulse_width, sample_rate);
            let y = self.osc2[0].next_with_width(a.osc2, (freq * ratio).min(top), a.pulse_width, sample_rate);
            if a.width <= 0.0 {
                let mono = x * (1.0 - mix) + y * mix;
                return (mono, mono);
            }
            // One copy: Width places osc 1 and osc 2 apart.
            let (x, y) = (x * (1.0 - mix), y * mix);
            let ((xl, xr), (yl, yr)) = (spread(-a.width), spread(a.width));
            return (x * xl + y * yl, x * xr + y * yr);
        }
        self.lay_out(copies, a.unison_detune_cents, a.width);
        let (mut l, mut r) = (0.0, 0.0);
        for k in 0..copies {
            let f = (freq * self.ratios[k]).min(top);
            let x = self.osc1[k].next_with_width(a.osc1, f, a.pulse_width, sample_rate);
            let y = self.osc2[k].next_with_width(a.osc2, (f * ratio).min(top), a.pulse_width, sample_rate);
            let pair = x * (1.0 - mix) + y * mix;
            l += pair * self.gains[k].0;
            r += pair * self.gains[k].1;
        }
        // Unrelated copies add up by their power, so this keeps the level about where one copy is.
        let scale = 1.0 / (copies as f32).sqrt();
        (l * scale, r * scale)
    }

    /// Detunes the copies evenly from −detune/2 to +detune/2 cents and spreads them from −width to +width.
    fn lay_out(&mut self, copies: usize, detune_cents: f32, width: f32) {
        if self.layout_for == Some((copies, detune_cents, width)) {
            return;
        }
        for k in 0..copies {
            let t = 2.0 * k as f32 / (copies - 1) as f32 - 1.0;
            self.ratios[k] = (t * detune_cents / 2.0 / 1200.0).exp2();
            self.gains[k] = spread(t * width);
        }
        self.layout_for = Some((copies, detune_cents, width));
    }
}

/// Equal-power placement at full level in the centre: −1 is hard left, 1 hard right.
fn spread(pan: f32) -> (f32, f32) {
    if pan == 0.0 {
        return (1.0, 1.0);
    }
    let angle = (pan.clamp(-1.0, 1.0) + 1.0) * FRAC_PI_4;
    (SQRT_2 * angle.cos(), SQRT_2 * angle.sin())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spread_is_full_in_the_centre_and_one_sided_at_the_ends() {
        assert_eq!(spread(0.0), (1.0, 1.0));
        let (l, r) = spread(-1.0);
        assert!((l - SQRT_2).abs() < 1e-6 && r.abs() < 1e-6);
        let (l, r) = spread(0.5);
        assert!((l * l + r * r - 2.0).abs() < 1e-5 && r > l);
    }
}
