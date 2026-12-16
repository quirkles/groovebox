//! A synth track: voice allocation, poly or mono with glide, and the current preset.

use super::presets::{SynthPreset, presets_for};
use super::voice::SynthVoice;
use crate::audio::dsp::env::AdsrParams;
use crate::audio::params::knob_scale;
use crate::project::TrackId;

pub const POLY_VOICES: usize = 8;
const STACK: usize = 16;

pub struct SynthTrack {
    voices: [SynthVoice; POLY_VOICES],
    mono: bool,
    /// Mono: keys held, most recent last.
    stack: [u8; STACK],
    stack_len: usize,
    presets: &'static [SynthPreset],
    preset: SynthPreset,
    amp_env: AdsrParams,
    attack_knob: f32,
    release_knob: f32,
    sample_rate: f32,
    clock: u64,
}

impl SynthTrack {
    pub fn new(track: TrackId, sample_rate: f32) -> Self {
        let presets = presets_for(track);
        let preset = presets.first().copied().expect("synth tracks have presets");
        let mut seed = 0;
        let voices = [(); POLY_VOICES].map(|_| {
            seed += 7_919;
            SynthVoice::new(seed)
        });
        let mut tr = SynthTrack {
            voices,
            mono: track != TrackId::Chords,
            stack: [0; STACK],
            stack_len: 0,
            presets,
            preset,
            amp_env: preset.amp_env,
            attack_knob: 0.5,
            release_knob: 0.5,
            sample_rate,
            clock: 0,
        };
        tr.update_env();
        tr
    }

    pub fn set_preset(&mut self, idx: usize) {
        if let Some(p) = self.presets.get(idx) {
            self.preset = *p;
            self.update_env();
        }
    }

    pub fn set_shape(&mut self, attack_knob: f32, release_knob: f32) {
        self.attack_knob = attack_knob;
        self.release_knob = release_knob;
        self.update_env();
    }

    fn update_env(&mut self) {
        self.amp_env = AdsrParams {
            attack: self.preset.amp_env.attack * knob_scale(self.attack_knob),
            release: self.preset.amp_env.release * knob_scale(self.release_knob),
            ..self.preset.amp_env
        };
    }

    pub fn note_on(&mut self, pitch: u8, velocity: f32) {
        self.clock += 1;
        if self.mono {
            let legato = self.stack_len > 0;
            self.stack_remove(pitch);
            if self.stack_len == STACK {
                self.stack.copy_within(1.., 0);
                self.stack_len -= 1;
            }
            self.stack[self.stack_len] = pitch;
            self.stack_len += 1;
            let glide = self.preset.glide > 0.0;
            let voice = &mut self.voices[0];
            if legato && glide && voice.gate {
                voice.legato(pitch, true);
            } else {
                voice.start(pitch, velocity, self.clock, glide);
            }
            return;
        }
        let idx = self
            .voices
            .iter()
            .position(|v| v.is_idle())
            .or_else(|| self.voices.iter().position(|v| v.pitch == pitch))
            .or_else(|| oldest(&self.voices, |v| !v.gate))
            .or_else(|| oldest(&self.voices, |_| true))
            .unwrap_or(0);
        self.voices[idx].start(pitch, velocity, self.clock, false);
    }

    pub fn note_off(&mut self, pitch: u8) {
        if self.mono {
            let was_top = self.stack_len > 0 && self.stack[self.stack_len - 1] == pitch;
            if !self.stack_remove(pitch) || !was_top {
                return;
            }
            let glide = self.preset.glide > 0.0;
            match self.stack_len {
                0 => self.voices[0].release(),
                n => self.voices[0].legato(self.stack[n - 1], glide),
            }
            return;
        }
        for v in self.voices.iter_mut().filter(|v| v.gate && v.pitch == pitch) {
            v.release();
        }
    }

    /// Removes `pitch` from the mono stack; returns whether it was there.
    fn stack_remove(&mut self, pitch: u8) -> bool {
        let Some(i) = self.stack[..self.stack_len].iter().position(|&p| p == pitch) else {
            return false;
        };
        self.stack.copy_within(i + 1..self.stack_len, i);
        self.stack_len -= 1;
        true
    }

    pub fn all_off(&mut self) {
        self.stack_len = 0;
        for v in &mut self.voices {
            v.release();
        }
    }

    pub fn render(&mut self) -> f32 {
        let (preset, env, sr) = (&self.preset, &self.amp_env, self.sample_rate);
        self.voices.iter_mut().map(|v| v.render(preset, env, sr)).sum()
    }

    pub fn active_voices(&self) -> usize {
        self.voices.iter().filter(|v| !v.is_idle()).count()
    }

    pub fn sounding_pitches(&self) -> [Option<u8>; POLY_VOICES] {
        self.voices.map(|v| (!v.is_idle()).then_some(v.pitch))
    }

    /// Mono tracks: the key currently held, if any.
    pub fn gated_pitch(&self) -> Option<u8> {
        (self.mono && self.stack_len > 0).then(|| self.stack[self.stack_len - 1])
    }
}

/// Index of the oldest voice matching `pred`.
fn oldest(voices: &[SynthVoice], pred: impl Fn(&SynthVoice) -> bool) -> Option<usize> {
    voices.iter().enumerate().filter(|(_, v)| pred(v)).min_by_key(|(_, v)| v.age).map(|(i, _)| i)
}

#[cfg(test)]
mod tests {
    use super::*;
    use TrackId::{Bass, Chords, Lead};

    const SR: f32 = 48_000.0;

    fn render(tr: &mut SynthTrack, secs: f32) -> Vec<f32> {
        (0..(secs * SR) as usize).map(|_| tr.render()).collect()
    }

    fn peak(s: &[f32]) -> f32 {
        s.iter().fold(0.0f32, |m, x| m.max(x.abs()))
    }

    fn rms(s: &[f32]) -> f32 {
        (s.iter().map(|x| x * x).sum::<f32>() / s.len() as f32).sqrt()
    }

    #[test]
    fn poly_uses_one_voice_per_note() {
        let mut tr = SynthTrack::new(Chords, SR);
        for p in [60, 64, 67] {
            tr.note_on(p, 0.8);
        }
        assert_eq!(tr.active_voices(), 3);
    }

    #[test]
    fn ninth_note_steals_oldest() {
        let mut tr = SynthTrack::new(Chords, SR);
        for p in 60..=68 {
            tr.note_on(p, 0.8);
            tr.render();
        }
        assert_eq!(tr.active_voices(), 8);
        let p = tr.sounding_pitches();
        assert!(!p.contains(&Some(60)) && p.contains(&Some(68)), "{p:?}");
    }

    #[test]
    fn mono_returns_to_held_note() {
        let mut tr = SynthTrack::new(Bass, SR);
        tr.note_on(36, 0.8);
        tr.note_on(43, 0.8);
        assert_eq!(tr.gated_pitch(), Some(43));
        tr.note_off(43);
        assert_eq!(tr.gated_pitch(), Some(36));
        tr.note_off(36);
        assert_eq!(tr.gated_pitch(), None);
    }

    #[test]
    fn note_off_for_unheld_pitch_is_ignored() {
        let mut tr = SynthTrack::new(Chords, SR);
        tr.note_on(60, 0.8);
        tr.note_off(61);
        let s = render(&mut tr, 0.2);
        assert_eq!(tr.active_voices(), 1);
        assert!(peak(&s[s.len() - 480..]) > 0.001);
    }

    #[test]
    fn every_preset_is_finite_and_bounded_under_a_full_chord() {
        for t in [Chords, Lead, Bass] {
            for idx in 0..presets_for(t).len() {
                let mut tr = SynthTrack::new(t, SR);
                tr.set_preset(idx);
                for i in 0..8 {
                    tr.note_on(48 + 3 * i, 1.0);
                }
                let s = render(&mut tr, 1.0);
                let name = presets_for(t)[idx].name;
                assert!(s.iter().all(|x| x.is_finite()), "{name}");
                assert!(peak(&s) <= 1.5, "{name} peak {}", peak(&s));
                assert!(peak(&s) >= 0.05, "{name} peak {}", peak(&s));
            }
        }
    }

    #[test]
    fn all_off_goes_silent() {
        let mut tr = SynthTrack::new(Chords, SR);
        for p in [60, 64, 67] {
            tr.note_on(p, 0.8);
        }
        render(&mut tr, 0.2);
        tr.all_off();
        let s = render(&mut tr, 3.0);
        assert!(peak(&s[s.len() - 4_800..]) < 0.001);
        assert_eq!(tr.active_voices(), 0);
    }

    #[test]
    fn attack_knob_changes_attack() {
        let first_50ms = |attack: f32| {
            let mut tr = SynthTrack::new(Chords, SR);
            tr.set_preset(0);
            tr.set_shape(attack, 0.5);
            tr.note_on(60, 0.8);
            rms(&render(&mut tr, 0.05))
        };
        assert!(first_50ms(0.0) > first_50ms(1.0));
    }

    #[test]
    fn glide_slides_between_legato_notes() {
        let mut tr = SynthTrack::new(Lead, SR);
        tr.set_preset(0);
        tr.note_on(60, 0.8);
        render(&mut tr, 0.1);
        tr.note_on(72, 0.8);
        assert_eq!(tr.gated_pitch(), Some(72));
        assert_eq!(tr.active_voices(), 1);
    }
}
