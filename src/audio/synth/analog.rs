//! The analog engine's oscillators: up to seven detuned copies of the oscillator pair, spread
//! across left and right.

use std::f32::consts::{FRAC_PI_4, SQRT_2};

use super::presets::Analog;
use crate::audio::dsp::osc::{Noise, Osc, raw_value};

pub(super) const MAX_UNISON: usize = 7;
/// Below this, sync sounds are filtered out (their DC blocker's corner).
const SYNC_DC_HZ: f32 = 10.0;

#[derive(Clone, Copy, Default)]
pub(super) struct UnisonBank {
    osc1: [Osc; MAX_UNISON],
    osc2: [Osc; MAX_UNISON],
    /// Each copy's pitch multiplier and (left, right) gains, for `layout_for`.
    ratios: [f32; MAX_UNISON],
    gains: [(f32, f32); MAX_UNISON],
    /// The (copies, detune, width) the ratios and gains were worked out for.
    layout_for: Option<(usize, f32, f32)>,
    /// The second half of each copy's last sync restart smoothing, added to its next sample.
    sync_carry: [f32; MAX_UNISON],
    /// The DC blocker's last (input, output) on the left and right, for sync sounds.
    dc: [(f32, f32); 2],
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
        self.sync_carry = [0.0; MAX_UNISON];
        self.dc = [(0.0, 0.0); 2];
    }

    /// Gives every copy a random place in its cycle, so the copies don't start in step.
    pub fn scatter(&mut self, noise: &mut Noise) {
        for osc in self.osc1.iter_mut().chain(self.osc2.iter_mut()) {
            osc.set_phase(0.5 * (noise.next() + 1.0));
        }
    }

    /// One (left, right) sample of the oscillator pairs. The voice adds the sub and noise.
    pub fn render(&mut self, a: &Analog, freq: f32, sample_rate: f32) -> (f32, f32) {
        let (l, r) = self.render_pairs(a, freq, sample_rate);
        if !a.sync {
            return (l, r);
        }
        // Cut short every cycle, a synced oscillator averages away from zero. A one-pole high-pass
        // at about 10 Hz takes that out, as the output coupling of a hardware synth does.
        let pole = 1.0 - std::f32::consts::TAU * SYNC_DC_HZ / sample_rate;
        let mut block = |k: usize, x: f32| {
            let (x1, y1) = self.dc[k];
            let y = x - x1 + pole * y1;
            self.dc[k] = (x, y);
            y
        };
        (block(0, l), block(1, r))
    }

    fn render_pairs(&mut self, a: &Analog, freq: f32, sample_rate: f32) -> (f32, f32) {
        let top = 0.45 * sample_rate;
        let ratio = 2.0f32.powf((a.osc2_semitones + a.osc2_detune_cents / 100.0) / 12.0);
        let mix = a.osc_mix;
        let copies = (a.unison as usize).clamp(1, MAX_UNISON);
        if copies == 1 {
            let (x, y) = self.pair(0, a, freq, (freq * ratio).min(top), sample_rate);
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
            let (x, y) = self.pair(k, a, f, (f * ratio).min(top), sample_rate);
            let pair = x * (1.0 - mix) + y * mix;
            l += pair * self.gains[k].0;
            r += pair * self.gains[k].1;
        }
        // Unrelated copies add up by their power, so this keeps the level about where one copy is.
        let scale = 1.0 / (copies as f32).sqrt();
        (l * scale, r * scale)
    }

    /// One sample of copy `k`'s oscillator pair, osc 1 at `f1` and osc 2 at `f2`. With sync on,
    /// osc 2 restarts whenever osc 1 finishes a cycle.
    fn pair(&mut self, k: usize, a: &Analog, f1: f32, f2: f32, sample_rate: f32) -> (f32, f32) {
        let x = self.osc1[k].next_with_width(a.osc1, f1, a.pulse_width, sample_rate);
        let t2 = self.osc2[k].phase();
        let mut y = self.osc2[k].next_with_width(a.osc2, f2, a.pulse_width, sample_rate);
        if a.sync {
            y += std::mem::take(&mut self.sync_carry[k]);
            let dt1 = (f1 / sample_rate).clamp(0.0, 0.5);
            let p1 = self.osc1[k].phase();
            if dt1 > 0.0 && p1 < dt1 {
                // Osc 1 wrapped during this sample; `after` is the share of it since then.
                let after = p1 / dt1;
                let dt2 = (f2 / sample_rate).clamp(0.0, 0.5);
                // Where osc 2 had got to when osc 1 restarted it, counting past the end of its cycle.
                let at_sync = t2 + (1.0 - after) * dt2;
                let reached = at_sync.rem_euclid(1.0);
                self.osc2[k].set_phase(after * dt2);
                // The jump osc 2 makes at the restart, smoothed as the saw's own edge is
                // (PolyBLEP): part on this sample, before the jump, the rest on the next. Just
                // past the start of its cycle, osc 2 will smooth the next sample for a wrap of its
                // own; the restart takes that wrap's place.
                let start = raw_value(a.osc2, 0.0, a.pulse_width);
                let jump = 0.5 * (start - raw_value(a.osc2, reached, a.pulse_width));
                let own = 0.5 * (start - raw_value(a.osc2, 1.0 - f32::EPSILON, a.pulse_width));
                y += jump * after * after;
                let mut carry = -(jump - own) * (1.0 - after) * (1.0 - after);
                if at_sync >= 1.0 {
                    // Osc 2 finished a cycle of its own just before the restart, `since` samples
                    // before the next one: that edge's second half is still due.
                    let since = after + (at_sync - 1.0) / dt2;
                    carry -= own * (1.0 - since) * (1.0 - since);
                } else if t2 > 1.0 - dt2 {
                    // Osc 2 smoothed this sample for a wrap it was about to make, but the restart
                    // came first.
                    let early = 1.0 - (1.0 - t2) / dt2;
                    y -= own * early * early;
                }
                self.sync_carry[k] = carry;
            }
        }
        (x, y)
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
    use crate::audio::synth::presets::BASE_ANALOG;

    #[test]
    fn sync_edges_are_smoothed() {
        // 11.5 semitones up, osc 2 is 94% through its cycle when osc 1 restarts it, so a raw
        // restart drops 94% of the wave's swing within one sample. Smoothed, the drop is spread
        // over two samples and no single step reaches 85% of the swing. Measured before the
        // voice's filter, which would blur the difference.
        let a = Analog { osc2_semitones: 11.5, osc_mix: 1.0, sync: true, ..BASE_ANALOG };
        let mut bank = UnisonBank::new(1);
        let s: Vec<f32> = (0..48_000).map(|_| bank.render(&a, 523.25, 48_000.0).0).collect();
        let swing = s.iter().cloned().fold(f32::MIN, f32::max) - s.iter().cloned().fold(f32::MAX, f32::min);
        let step = s.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max);
        assert!(step < 0.85 * swing, "largest step {step} for a swing of {swing}");
    }

    #[test]
    fn sync_at_a_whole_number_ratio_changes_nothing() {
        // Osc 2 at the same pitch, an octave or two octaves up, in step with osc 1, finishes its
        // own cycles exactly where osc 1 restarts it: synced, it must sound as it does free,
        // with no smoothing doubled up or cancelled where the two edges meet. Compared over the
        // first 10 ms, before rounding in the free oscillator's phase pulls the two apart.
        let mut off = vec![];
        for semitones in [0.0, 12.0, 24.0] {
            for freq in [523.25, 2_093.0] {
                let free = Analog { osc2_semitones: semitones, osc_mix: 1.0, width: 0.0, ..BASE_ANALOG };
                let synced = Analog { sync: true, ..free };
                let (mut a, mut b) = (UnisonBank::new(1), UnisonBank::new(1));
                let pole = 1.0 - std::f32::consts::TAU * SYNC_DC_HZ / 48_000.0;
                let (mut x1, mut y1) = (0.0f32, 0.0f32);
                let mut worst = 0.0f32;
                for _ in 0..480 {
                    let x = a.render(&free, freq, 48_000.0).0;
                    let y = x - x1 + pole * y1;
                    (x1, y1) = (x, y);
                    worst = worst.max((b.render(&synced, freq, 48_000.0).0 - y).abs());
                }
                if worst >= 1e-3 {
                    off.push(format!("{semitones} st at {freq} Hz: off by {worst}"));
                }
            }
        }
        assert!(off.is_empty(), "{off:?}");
    }

    #[test]
    fn sync_leaves_no_dc_offset() {
        // Cut short every cycle, a synced saw averages below zero. Like a hardware synth's
        // output, the bank lets none of that through.
        let a = Analog { osc2_semitones: 10.0, osc_mix: 1.0, sync: true, ..BASE_ANALOG };
        let mut bank = UnisonBank::new(1);
        let s: Vec<f32> = (0..48_000).map(|_| bank.render(&a, 261.63, 48_000.0).0).collect();
        let mean = s[24_000..].iter().sum::<f32>() / 24_000.0;
        assert!(mean.abs() < 0.005, "{mean}");
    }

    #[test]
    fn spread_is_full_in_the_centre_and_one_sided_at_the_ends() {
        assert_eq!(spread(0.0), (1.0, 1.0));
        let (l, r) = spread(-1.0);
        assert!((l - SQRT_2).abs() < 1e-6 && r.abs() < 1e-6);
        let (l, r) = spread(0.5);
        assert!((l * l + r * r - 2.0).abs() < 1e-5 && r > l);
    }
}
