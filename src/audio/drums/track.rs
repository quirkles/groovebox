//! The drum track: eight voices, the current kit, and the lo-fi crusher.

use super::kits::{DRUM_KINDS, DrumKind, kits};
use super::voice::DrumVoice;
use crate::audio::params::knob_scale;

pub struct DrumTrack {
    voices: [DrumVoice; 8],
    kit: usize,
    tune: f32,
    decay: f32,
    sample_rate: f32,
    crush_hold: u32,
    crush_sample: f32,
}

impl DrumTrack {
    pub fn new(sample_rate: f32) -> Self {
        let mut seed = 0;
        let voices = DRUM_KINDS.map(|kind| {
            seed += 104_729;
            DrumVoice::new(kind, seed)
        });
        DrumTrack { voices, kit: 0, tune: 1.0, decay: 1.0, sample_rate, crush_hold: 0, crush_sample: 0.0 }
    }

    pub fn set_kit(&mut self, idx: usize) {
        if idx < kits().len() {
            self.kit = idx;
        }
    }

    /// Tune ×0.5 to ×2, decay ×0.25 to ×4; 0.5 leaves the kit as designed.
    pub fn set_shape(&mut self, tune_knob: f32, decay_knob: f32) {
        self.tune = 2.0f32.powf(2.0 * tune_knob.clamp(0.0, 1.0) - 1.0);
        self.decay = knob_scale(decay_knob);
    }

    /// Drum 8 and above are ignored. A closed hat cuts off a ringing open hat.
    pub fn trigger(&mut self, drum: u8, velocity: f32) {
        let Some(kind) = DRUM_KINDS.get(drum as usize) else {
            return;
        };
        if *kind == DrumKind::ClosedHat {
            self.voices[open_hat()].choke(self.sample_rate);
        }
        let sound = kits()[self.kit].sounds[drum as usize];
        self.voices[drum as usize].trigger(&sound, velocity, self.tune, self.decay, self.sample_rate);
    }

    pub fn all_off(&mut self) {
        for v in &mut self.voices {
            v.choke(self.sample_rate);
        }
    }

    pub fn render(&mut self) -> f32 {
        let sr = self.sample_rate;
        let dry: f32 = self.voices.iter_mut().map(|v| v.render(sr)).sum();
        let crush = kits()[self.kit].crush;
        if crush <= 0.0 {
            return dry;
        }
        // Hold each sample for a few frames and round it to fewer levels.
        let hold = 1 + (crush * 5.0) as u32;
        if self.crush_hold == 0 {
            let levels = 2.0f32.powf(12.0 - crush * 7.0);
            self.crush_sample = (dry * levels).round() / levels;
        }
        self.crush_hold = (self.crush_hold + 1) % hold;
        self.crush_sample
    }

    pub fn voice_level(&self, drum: u8) -> f32 {
        self.voices.get(drum as usize).map_or(0.0, |v| v.level())
    }
}

fn open_hat() -> usize {
    DRUM_KINDS.iter().position(|k| *k == DrumKind::OpenHat).expect("open hat is in the kit")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::test_util::laptop_speaker_db;

    const SR: f32 = 48_000.0;

    fn render(tr: &mut DrumTrack, secs: f32) -> Vec<f32> {
        (0..(secs * SR) as usize).map(|_| tr.render()).collect()
    }

    fn peak(s: &[f32]) -> f32 {
        s.iter().fold(0.0f32, |m, x| m.max(x.abs()))
    }

    fn energy(s: &[f32]) -> f32 {
        s.iter().map(|x| x * x).sum()
    }

    #[test]
    fn every_drum_sound_is_audible_and_decays() {
        for (k, kit) in kits().iter().enumerate() {
            for d in 0..8u8 {
                let mut tr = DrumTrack::new(SR);
                tr.set_kit(k);
                tr.trigger(d, 1.0);
                let s = render(&mut tr, 2.0);
                let label = format!("{} {}", kit.name, DRUM_KINDS[d as usize].name());
                assert!(s.iter().all(|x| x.is_finite()), "{label}");
                assert!((0.1..=1.5).contains(&peak(&s)), "{label} peak {}", peak(&s));
                assert!(peak(&s[s.len() - 4_800..]) < 0.001, "{label} tail");
            }
        }
    }

    /// Level in dB over the first 200 ms of one hit at velocity 0.8: about the span the ear adds
    /// up a short sound's loudness over.
    fn hit_level(kit: usize, drum: u8) -> f32 {
        let mut tr = DrumTrack::new(SR);
        tr.set_kit(kit);
        tr.trigger(drum, 0.8);
        let s = render(&mut tr, 0.2);
        10.0 * (energy(&s) / s.len() as f32).log10()
    }

    #[test]
    fn closed_hat_sits_near_the_clap_in_every_kit() {
        let mut off = vec![];
        for (k, kit) in kits().iter().enumerate() {
            let diff = hit_level(k, 3) - hit_level(k, 2);
            if !(-3.0..=1.0).contains(&diff) {
                off.push(format!("{} {diff:+.1} dB", kit.name));
            }
        }
        assert!(off.is_empty(), "closed hat against clap: {off:?}");
    }

    #[test]
    fn low_tom_carries_on_laptop_speakers() {
        // A low tom is mostly a sine at 80–110 Hz, which laptop speakers barely play. Its pitch
        // sweep and drive put enough of it higher up to land within 3 dB of the high tom there.
        let mut off = vec![];
        for (k, kit) in kits().iter().enumerate() {
            let heard = |drum: u8| {
                let mut tr = DrumTrack::new(SR);
                tr.set_kit(k);
                tr.trigger(drum, 0.8);
                laptop_speaker_db(&render(&mut tr, 0.2), SR)
            };
            let diff = heard(5) - heard(6);
            if diff < -3.0 {
                off.push(format!("{} {diff:+.1} dB", kit.name));
            }
        }
        assert!(off.is_empty(), "low tom against high tom on laptop speakers: {off:?}");
    }

    #[test]
    fn closed_hat_chokes_open_hat() {
        let mut tr = DrumTrack::new(SR);
        tr.trigger(4, 1.0);
        render(&mut tr, 0.05);
        assert!(tr.voice_level(4) > 0.1);
        tr.trigger(3, 1.0);
        render(&mut tr, 0.01);
        assert!(tr.voice_level(4) < 0.01);
    }

    #[test]
    fn decay_knob_lengthens_sounds() {
        let tail = |decay: f32| {
            let mut tr = DrumTrack::new(SR);
            tr.set_shape(0.5, decay);
            tr.trigger(0, 1.0);
            let s = render(&mut tr, 0.6);
            energy(&s[9_600..])
        };
        assert!(tail(1.0) > tail(0.0));
    }

    #[test]
    fn accent_is_louder() {
        let hit = |v: f32| {
            let mut tr = DrumTrack::new(SR);
            tr.trigger(0, v);
            peak(&render(&mut tr, 0.1))
        };
        assert!(hit(1.0) > hit(0.8));
    }

    #[test]
    fn unknown_drum_is_ignored() {
        let mut tr = DrumTrack::new(SR);
        tr.trigger(9, 1.0);
        assert!(render(&mut tr, 0.1).iter().all(|x| *x == 0.0));
    }

    #[test]
    fn all_off_silences_quickly() {
        let mut tr = DrumTrack::new(SR);
        tr.trigger(4, 1.0);
        render(&mut tr, 0.01);
        tr.all_off();
        render(&mut tr, 0.02);
        assert!((0..8).all(|d| tr.voice_level(d) < 0.001));
    }

    #[test]
    fn kinds_line_up_with_indices() {
        assert_eq!(DRUM_KINDS[3], DrumKind::ClosedHat);
        assert_eq!(DRUM_KINDS[4], DrumKind::OpenHat);
    }
}
