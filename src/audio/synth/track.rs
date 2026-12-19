//! A synth track: voice allocation, poly or mono with glide, the current preset, and the
//! sound-shaping knobs (envelope, Cutoff/Resonance, LFO) every voice reads.

use super::presets::{SynthPreset, index_of, library};
use super::voice::{SynthVoice, VoiceMod};
use crate::audio::dsp::env::AdsrParams;
use crate::audio::dsp::lfo::Lfo;
use crate::audio::dsp::smooth::Smoothed;
use crate::audio::params::{FLAT_Q, MAX_Q, centred, knob_scale, lfo_hz, octaves};
use crate::project::{LfoTrigger, TrackId, TrackParams};

/// Knob moves glide over about this long, so they never click.
const SMOOTH_S: f32 = 0.01;
/// The LFO's output can't cross its whole range faster than this, so a square, saw or
/// sample-and-hold jump (or a restart or re-sync) is a quick glide instead of a click.
const LFO_DECLICK_S: f32 = 0.002;

pub const POLY_VOICES: usize = 8;
const STACK: usize = 16;

pub struct SynthTrack {
    voices: [SynthVoice; POLY_VOICES],
    mono: bool,
    /// Mono: keys held, most recent last.
    stack: [u8; STACK],
    stack_len: usize,
    preset: SynthPreset,
    /// `preset` with the Detune/Width or Ratio/Feedback knobs applied: what the voices play.
    voiced: SynthPreset,
    /// Shape (0..=1) as the sound made it, and as the Shape knob has moved it.
    shape_base: f32,
    shape: f32,
    amp_env: AdsrParams,
    knobs: TrackParams,
    /// The three engine knobs, gliding to where they were turned so a turn never clicks.
    engine_knobs: [Smoothed; 3],
    cutoff: Smoothed,
    resonance: Smoothed,
    lfo: Lfo,
    lfo_hz: f32,
    /// The LFO value in use, following the raw LFO no faster than `lfo_step` per sample.
    lfo_now: f32,
    lfo_step: f32,
    bpm: f32,
    sample_rate: f32,
    clock: u64,
}

impl SynthTrack {
    pub fn new(track: TrackId, sample_rate: f32) -> Self {
        let preset = library()[index_of(track, "")];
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
            preset,
            voiced: preset,
            shape_base: 0.0,
            shape: 0.0,
            amp_env: preset.amp_env,
            knobs: TrackParams::default(),
            engine_knobs: TrackParams::default().engine.map(|v| Smoothed::new(v, SMOOTH_S, sample_rate)),
            cutoff: Smoothed::new(preset.cutoff_hz, SMOOTH_S, sample_rate),
            resonance: Smoothed::new(preset.resonance, SMOOTH_S, sample_rate),
            lfo: Lfo::new(track.index() as u32 * 7_877 + 1),
            lfo_hz: 1.0,
            lfo_now: 0.0,
            lfo_step: 2.0 / (LFO_DECLICK_S * sample_rate),
            bpm: 120.0,
            sample_rate,
            clock: 0,
        };
        tr.apply_knobs();
        tr
    }

    /// Loads the library's sound number `idx`. Knob positions stay put, so the same tweaks carry
    /// over to the new sound.
    pub fn set_preset(&mut self, idx: usize) {
        if let Some(p) = library().get(idx) {
            self.set_sound(*p);
        }
    }

    /// Loads any sound, keeping the knob positions as `set_preset` does.
    pub fn set_sound(&mut self, sound: SynthPreset) {
        self.preset = sound;
        self.apply_knobs();
    }

    pub fn set_params(&mut self, params: &TrackParams) {
        self.knobs = *params;
        self.apply_knobs();
    }

    pub fn set_tempo(&mut self, bpm: f32) {
        self.bpm = bpm;
        self.apply_knobs();
    }

    /// Called once per audio block. `Some(tick)` means playing, with the transport at `tick`:
    /// a free-running synced LFO then lines up with the beat. Stopped, it just keeps running.
    pub fn sync_lfo(&mut self, transport_tick: Option<f64>) {
        if self.knobs.lfo_trigger != LfoTrigger::Free {
            return;
        }
        if let (Some(ticks), Some(tick)) = (self.knobs.lfo_sync.ticks(), transport_tick) {
            self.lfo.lock((tick / ticks as f64).rem_euclid(1.0) as f32);
        }
    }

    /// Works out the envelope, filter and LFO speed from the preset and the knobs.
    fn apply_knobs(&mut self) {
        let (k, p) = (&self.knobs, &self.preset);
        self.amp_env = AdsrParams {
            attack: p.amp_env.attack * knob_scale(k.attack),
            decay: p.amp_env.decay * knob_scale(k.decay),
            sustain: centred(k.sustain, 0.0, p.amp_env.sustain, 1.0),
            release: p.amp_env.release * knob_scale(k.release),
        };
        let cutoff = p.cutoff_hz * octaves(k.cutoff, 3.0);
        let q = centred(k.resonance, FLAT_Q.min(p.resonance), p.resonance, MAX_Q.max(p.resonance));
        let engine_knobs = k.engine;
        self.shape_base = p.engine.shape();
        self.lfo_hz = lfo_hz(k.lfo_sync, k.lfo_rate, self.bpm);
        if self.active_voices() == 0 {
            // Nothing is sounding, so there's nothing to click: go straight there.
            self.cutoff = Smoothed::new(cutoff, SMOOTH_S, self.sample_rate);
            self.resonance = Smoothed::new(q, SMOOTH_S, self.sample_rate);
            self.engine_knobs = engine_knobs.map(|v| Smoothed::new(v, SMOOTH_S, self.sample_rate));
        } else {
            self.cutoff.set(cutoff);
            self.resonance.set(q);
            for (s, v) in self.engine_knobs.iter_mut().zip(engine_knobs) {
                s.set(v);
            }
        }
        self.voice_engine(self.engine_knobs.map(|s| s.value()));
    }

    /// The sound with the engine knobs at `knobs`: what the voices play.
    fn voice_engine(&mut self, knobs: [f32; 3]) {
        self.voiced = self.preset.with_engine_knobs(knobs);
        self.shape = centred(knobs[0], 0.0, self.shape_base, 1.0);
    }

    pub fn note_on(&mut self, pitch: u8, velocity: f32) {
        self.clock += 1;
        let none_held = if self.mono { self.stack_len == 0 } else { !self.voices.iter().any(|v| v.gate) };
        if none_held && self.knobs.lfo_trigger == LfoTrigger::Note {
            self.lfo.restart();
        }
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

    /// The next (left, right) sample.
    pub fn render(&mut self) -> (f32, f32) {
        if !self.engine_knobs.iter().all(Smoothed::settled) {
            let now = self.engine_knobs.each_mut().map(|s| s.next());
            self.voice_engine(now);
        }
        let k = &self.knobs;
        let raw = self.lfo.next(k.lfo_wave, self.lfo_hz, self.sample_rate);
        self.lfo_now += (raw - self.lfo_now).clamp(-self.lfo_step, self.lfo_step);
        let lfo = self.lfo_now;
        let m = VoiceMod {
            amp_env: self.amp_env,
            cutoff_hz: self.cutoff.next(),
            resonance: self.resonance.next(),
            env_filter_oct: 4.0 * k.env_filter,
            env_pitch_semi: 12.0 * k.env_pitch,
            lfo_filter_oct: 3.0 * k.lfo_filter * lfo,
            lfo_pitch_semi: 2.0 * k.lfo_pitch * lfo,
            shape: self.shape,
            shape_base: self.shape_base,
            env_shape: 0.5 * k.env_shape,
            lfo_shape: 0.5 * k.lfo_shape * lfo,
        };
        let (preset, sr) = (&self.voiced, self.sample_rate);
        let (mut l, mut r) = (0.0, 0.0);
        for v in &mut self.voices {
            let (vl, vr) = v.render(preset, &m, sr);
            l += vl;
            r += vr;
        }
        // Tremolo: full volume at the LFO's top, down by `lfo_volume` at its bottom.
        let tremolo = 1.0 - k.lfo_volume * (1.0 - lfo) * 0.5;
        (l * tremolo, r * tremolo)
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
    use super::super::presets::{Analog, BASE, BASE_ANALOG, BASE_FM, Engine, Fm, Kind, PitchDrop, Pwm, env};
    use crate::audio::dsp::osc::Wave;
    use crate::audio::test_util::{brightness, fingerprint, laptop_speaker_db, zero_crossings};
    use crate::project::{LfoSync, LfoTrigger, LfoWave, TrackParams};
    use TrackId::{Bass, Chords, Lead};

    const SR: f32 = 48_000.0;

    /// The mid of the two sides: for a centred sound, exactly what the track used to put out in mono.
    fn mid((l, r): (f32, f32)) -> f32 {
        0.5 * (l + r)
    }

    fn render(tr: &mut SynthTrack, secs: f32) -> Vec<f32> {
        (0..(secs * SR) as usize).map(|_| mid(tr.render())).collect()
    }

    fn render_stereo(tr: &mut SynthTrack, secs: f32) -> Vec<(f32, f32)> {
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
            for idx in 0..library().len() {
                let mut tr = SynthTrack::new(t, SR);
                tr.set_preset(idx);
                for i in 0..8 {
                    tr.note_on(48 + 3 * i, 1.0);
                }
                let s = render(&mut tr, 1.0);
                let name = library()[idx].name;
                // Bass and lead sounds are levelled for one note at a time. Eight of them stacked into
                // a chord on Chords add up past that; the master limiter catches it, and it stays finite.
                let one_note_kind = matches!(library()[idx].kind, Kind::Bass | Kind::Lead);
                let limit = if t == Chords && one_note_kind { 3.0 } else { 1.5 };
                assert!(s.iter().all(|x| x.is_finite()), "{name}");
                assert!(peak(&s) <= limit, "{name} peak {}", peak(&s));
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
            tr.set_params(&TrackParams { attack, ..TrackParams::default() });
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

    const PIN_SR: f32 = 44_100.0;

    /// Today's sound of every preset, recorded before the sound-shaping controls were added.
    const EXPECTED: &[(&str, [f64; 3])] = &[
        ("Warm Pad", [34.26911924554045, 709.2523405230331, 0.5460219922787932]),
        ("E-Piano", [155.26507139993035, 1201.394554746575, -0.01231399598777398]),
        ("Pluck", [6.916877594213346, 165.00086890698188, 0.0007364333438144024]),
        ("Organ", [189.59459319311026, 1317.6241982345978, 0.10392715493924388]),
        ("Strings", [18.78329050815134, 475.4076371312892, 0.008388510739826932]),
        ("Saw Lead", [99.20608320701243, 991.8156127678321, -0.0025625235442112678]),
        ("Square Lead", [318.2343389919048, 2045.9021311180754, -0.0005718524858153145]),
        ("Soft Sine", [373.1699695120731, 2248.890650735116, -0.02128666957713487]),
        ("Acid Lead", [367.98291210408405, 2034.5765931943256, -0.028988618702163703]),
        ("Sub Bass", [674.3551819550653, 2800.315025261338, -0.0023327697941472195]),
        ("Acid Bass", [356.95608565023053, 1842.6129308550817, 0.039763980559763885]),
        ("Pluck Bass", [23.13841992360987, 235.1224838350121, -0.007113040175258218]),
        ("FM Bass", [256.10539516311064, 1533.8985142513436, 0.0011200287788099093]),
    ];

    /// The 13 first sounds exactly as they were made, each with the track `EXPECTED` heard it on.
    /// Kept here so retuning the library can't hide a change in the engine itself.
    const ORIGINAL_SOUNDS: [(TrackId, SynthPreset); 13] = [
        (Chords,
        SynthPreset {
            name: "Warm Pad",
            kind: Kind::Pad,
            engine: Engine::Analog(Analog {
                osc2_detune_cents: 12.0,
                osc_mix: 0.5,
                ..BASE_ANALOG
            }),
            cutoff_hz: 900.0,
            resonance: 0.8,
            filter_env_hz: 600.0,
            filter_env: env(0.6, 1.0, 0.4, 1.0),
            amp_env: env(0.35, 0.5, 0.85, 1.2),
            gain: 0.16,
            ..BASE
        },),
        (Chords,
        SynthPreset {
            name: "E-Piano",
            kind: Kind::Keys,
            engine: Engine::Fm(Fm {
                algorithm: 1,
                ratios: [1.0, 1.0, 1.0],
                levels: [1.0, 0.0, 0.0],
                amount: 1.8,
                decay: 0.5,
                feedback: 0.0,
                stereo_detune_cents: 0.0,
            }),
            cutoff_hz: 8_000.0,
            amp_env: env(0.002, 1.5, 0.15, 0.4),
            gain: 0.22,
            ..BASE
        },),
        (Chords,
        SynthPreset {
            name: "Pluck",
            kind: Kind::PluckBell,
            engine: Engine::Analog(Analog {
                osc2: Wave::Square,
                osc_mix: 0.3,
                ..BASE_ANALOG
            }),
            cutoff_hz: 400.0,
            resonance: 1.2,
            filter_env_hz: 4_000.0,
            filter_env: env(0.001, 0.25, 0.0, 0.2),
            amp_env: env(0.002, 0.6, 0.0, 0.3),
            gain: 0.2,
            ..BASE
        },),
        (Chords,
        SynthPreset {
            name: "Organ",
            kind: Kind::Organ,
            engine: Engine::Analog(Analog {
                osc1: Wave::Sine,
                osc2: Wave::Sine,
                osc2_semitones: 12.0,
                osc_mix: 0.4,
                sub_level: 0.5,
                ..BASE_ANALOG
            }),
            cutoff_hz: 6_000.0,
            amp_env: env(0.01, 0.1, 1.0, 0.08),
            gain: 0.14,
            ..BASE
        },),
        (Chords,
        SynthPreset {
            name: "Strings",
            kind: Kind::Pad,
            engine: Engine::Analog(Analog {
                osc2_detune_cents: 18.0,
                osc_mix: 0.5,
                ..BASE_ANALOG
            }),
            cutoff_hz: 2_500.0,
            amp_env: env(0.5, 0.5, 0.9, 1.0),
            gain: 0.15,
            ..BASE
        },),
        (Lead,
        SynthPreset {
            name: "Saw Lead",
            kind: Kind::Lead,
            engine: Engine::Analog(Analog {
                osc2_detune_cents: 8.0,
                osc_mix: 0.5,
                ..BASE_ANALOG
            }),
            cutoff_hz: 2_500.0,
            resonance: 1.0,
            filter_env_hz: 2_000.0,
            filter_env: env(0.005, 0.3, 0.3, 0.3),
            amp_env: env(0.005, 0.2, 0.8, 0.25),
            glide: 0.05,
            gain: 0.32,
            ..BASE
        },),
        (Lead,
        SynthPreset {
            name: "Square Lead",
            kind: Kind::Lead,
            engine: Engine::Analog(Analog {
                osc1: Wave::Square,
                osc2: Wave::Square,
                osc2_semitones: 12.0,
                osc_mix: 0.25,
                ..BASE_ANALOG
            }),
            cutoff_hz: 3_000.0,
            resonance: 0.8,
            amp_env: env(0.005, 0.2, 0.8, 0.2),
            glide: 0.04,
            gain: 0.3,
            ..BASE
        },),
        (Lead,
        SynthPreset {
            name: "Soft Sine",
            kind: Kind::Lead,
            engine: Engine::Analog(Analog {
                osc1: Wave::Sine,
                osc2: Wave::Triangle,
                osc_mix: 0.2,
                ..BASE_ANALOG
            }),
            cutoff_hz: 5_000.0,
            amp_env: env(0.05, 0.2, 0.9, 0.4),
            glide: 0.08,
            gain: 0.4,
            ..BASE
        },),
        (Lead,
        SynthPreset {
            name: "Acid Lead",
            kind: Kind::Lead,
            cutoff_hz: 500.0,
            resonance: 3.5,
            filter_env_hz: 3_000.0,
            filter_env: env(0.001, 0.18, 0.0, 0.1),
            amp_env: env(0.002, 0.3, 0.7, 0.15),
            glide: 0.06,
            gain: 0.3,
            ..BASE
        },),
        (Bass,
        SynthPreset {
            name: "Sub Bass",
            kind: Kind::Bass,
            engine: Engine::Analog(Analog {
                osc1: Wave::Sine,
                osc2: Wave::Triangle,
                osc_mix: 0.2,
                ..BASE_ANALOG
            }),
            cutoff_hz: 800.0,
            amp_env: env(0.005, 0.2, 0.9, 0.12),
            gain: 0.55,
            ..BASE
        },),
        (Bass,
        SynthPreset {
            name: "Acid Bass",
            kind: Kind::Bass,
            cutoff_hz: 300.0,
            resonance: 3.0,
            filter_env_hz: 2_500.0,
            filter_env: env(0.001, 0.2, 0.0, 0.1),
            amp_env: env(0.002, 0.3, 0.6, 0.1),
            glide: 0.06,
            gain: 0.4,
            ..BASE
        },),
        (Bass,
        SynthPreset {
            name: "Pluck Bass",
            kind: Kind::Bass,
            engine: Engine::Analog(Analog {
                osc1: Wave::Square,
                osc_mix: 0.5,
                sub_level: 0.4,
                ..BASE_ANALOG
            }),
            cutoff_hz: 300.0,
            resonance: 1.0,
            filter_env_hz: 1_500.0,
            filter_env: env(0.001, 0.15, 0.0, 0.1),
            amp_env: env(0.002, 0.35, 0.0, 0.1),
            gain: 0.45,
            ..BASE
        },),
        (Bass,
        SynthPreset {
            name: "FM Bass",
            kind: Kind::Bass,
            engine: Engine::Fm(Fm {
                algorithm: 1,
                ratios: [1.0, 1.0, 1.0],
                levels: [1.0, 0.0, 0.0],
                amount: 3.0,
                decay: 0.25,
                feedback: 0.0,
                stereo_detune_cents: 0.0,
            }),
            cutoff_hz: 3_000.0,
            amp_env: env(0.002, 0.4, 0.5, 0.1),
            gain: 0.45,
            ..BASE
        },),
    ];

    fn pinned_render(t: TrackId, sound: SynthPreset) -> Vec<f32> {
        let mut tr = SynthTrack::new(t, PIN_SR);
        tr.set_sound(sound);
        tr.set_tempo(120.0);
        tr.set_params(&TrackParams::default());
        let n = (0.3 * PIN_SR) as usize;
        for p in [60, 64, 67] {
            tr.note_on(p, 0.8);
        }
        let mut s: Vec<f32> = (0..n).map(|_| mid(tr.render())).collect();
        for p in [60, 64, 67] {
            tr.note_off(p);
        }
        s.extend((0..n).map(|_| mid(tr.render())));
        s
    }

    #[test]
    fn presets_sound_as_before() {
        let mut got = vec![];
        for (t, sound) in ORIGINAL_SOUNDS {
            let f = crate::audio::test_util::fingerprint(&pinned_render(t, sound));
            println!("        (\"{}\", [{:?}, {:?}, {:?}]),", sound.name, f[0], f[1], f[2]);
            got.push((sound.name, f));
        }
        assert_eq!(got.len(), EXPECTED.len(), "paste the printed lines into EXPECTED");
        for ((name, f), (exp_name, exp)) in got.iter().zip(EXPECTED) {
            assert_eq!(name, exp_name);
            // Intel and Apple silicon round sin and exp a hair differently: Acid Lead's third
            // number, a sum close to zero, moves by 3e-6 between them. Any real change to a sound
            // moves these numbers by far more than 1e-5.
            for (a, b) in f.iter().zip(exp) {
                assert!((a - b).abs() <= 1e-5 * b.abs().max(1.0), "{name}: {f:?} vs {exp:?}");
            }
        }
    }

    fn preset(t: TrackId, name: &str) -> usize {
        let idx = index_of(t, name);
        assert_eq!(library()[idx].name, name);
        idx
    }

    fn shaped(t: TrackId, preset: usize, params: TrackParams) -> SynthTrack {
        let mut tr = SynthTrack::new(t, SR);
        tr.set_preset(preset);
        tr.set_tempo(120.0);
        tr.set_params(&params);
        tr
    }

    /// Renders in 128-sample blocks, telling the LFO before each one that the transport is stopped.
    fn run(tr: &mut SynthTrack, secs: f32) -> Vec<f32> {
        let n = (secs * SR) as usize;
        let mut out = Vec::with_capacity(n);
        while out.len() < n {
            tr.sync_lfo(None);
            for _ in 0..128.min(n - out.len()) {
                out.push(mid(tr.render()));
            }
        }
        out
    }

    fn play(t: TrackId, preset: usize, params: TrackParams, secs: f32) -> Vec<f32> {
        let mut tr = shaped(t, preset, params);
        tr.note_on(60, 0.8);
        run(&mut tr, secs)
    }

    fn window(s: &[f32], from: f32, to: f32) -> &[f32] {
        &s[(from * SR) as usize..(to * SR) as usize]
    }

    /// A square LFO on the volume, a quarter note long at 120 bpm: loud for 0.25 s, silent for 0.25 s.
    fn chopper(trigger: LfoTrigger) -> TrackParams {
        TrackParams {
            lfo_wave: LfoWave::Square,
            lfo_volume: 1.0,
            lfo_sync: LfoSync::Quarter,
            lfo_trigger: trigger,
            ..TrackParams::default()
        }
    }

    const LOUD: f32 = 0.01;
    const SILENT: f32 = 1e-4;

    #[test]
    fn cutoff_knob_darkens_and_brightens() {
        let saw = preset(Lead, "Saw Lead");
        let b = |cutoff| brightness(window(&play(Lead, saw, TrackParams { cutoff, ..TrackParams::default() }, 0.3), 0.1, 0.3));
        let (dark, mid, bright) = (b(0.0), b(0.5), b(1.0));
        assert!(dark < mid && mid < bright, "{dark} {mid} {bright}");
    }

    #[test]
    fn sustain_knob_sets_the_held_level() {
        let saw = preset(Lead, "Saw Lead");
        let held = |sustain| rms(window(&play(Lead, saw, TrackParams { sustain, ..TrackParams::default() }, 1.2), 1.0, 1.2));
        let (none, preset_level) = (held(0.0), held(0.5));
        assert!(none < 0.01 * preset_level, "{none} vs {preset_level}");
    }

    #[test]
    fn env_to_filter_opens_and_closes() {
        let saw = preset(Lead, "Saw Lead");
        let b = |env_filter| {
            brightness(window(&play(Lead, saw, TrackParams { env_filter, ..TrackParams::default() }, 0.25), 0.05, 0.25))
        };
        let (closed, none, open) = (b(-1.0), b(0.0), b(1.0));
        assert!(open > none && none > closed, "{closed} {none} {open}");
    }

    #[test]
    fn env_to_pitch_bends_up_an_octave() {
        let sine = preset(Lead, "Soft Sine");
        let crossings = |env_pitch| {
            let p = TrackParams { sustain: 1.0, env_pitch, ..TrackParams::default() };
            zero_crossings(window(&play(Lead, sine, p, 0.5), 0.3, 0.5)) as f32
        };
        let ratio = crossings(1.0) / crossings(0.0);
        assert!((1.8..=2.2).contains(&ratio), "{ratio}");
    }

    #[test]
    fn lfo_to_volume_follows_the_wave() {
        let mut tr = shaped(Lead, 0, chopper(LfoTrigger::Free));
        tr.note_on(60, 0.8);
        render(&mut tr, 0.1);
        tr.sync_lfo(Some(0.0));
        assert!(rms(&render(&mut tr, 0.01)) > LOUD);
        tr.sync_lfo(Some(48.0));
        render(&mut tr, 0.003); // the LFO's short de-click glide
        assert!(rms(&render(&mut tr, 0.01)) < SILENT);
    }

    #[test]
    fn free_synced_lfo_keeps_running_when_stopped() {
        let mut tr = shaped(Lead, 0, chopper(LfoTrigger::Free));
        tr.note_on(60, 0.8);
        tr.sync_lfo(Some(0.0));
        let s = run(&mut tr, 0.3);
        assert!(rms(window(&s, 0.0, 0.2)) > LOUD);
        assert!(rms(window(&s, 0.26, 0.3)) < SILENT);
    }

    #[test]
    fn note_trigger_restarts_the_lfo() {
        for (trigger, restarts) in [(LfoTrigger::Note, true), (LfoTrigger::Free, false)] {
            let mut tr = shaped(Lead, 0, chopper(trigger));
            tr.note_on(60, 0.8);
            let s = run(&mut tr, 0.3);
            assert!(rms(window(&s, 0.26, 0.3)) < SILENT, "{trigger:?}");
            tr.note_off(60);
            tr.note_on(62, 0.8);
            let after = rms(&run(&mut tr, 0.01));
            assert_eq!(after > LOUD, restarts, "{trigger:?}: {after}");
        }
    }

    #[test]
    fn note_trigger_ignores_notes_while_one_is_held() {
        let mut tr = shaped(Chords, preset(Chords, "Organ"), chopper(LfoTrigger::Note));
        tr.note_on(60, 0.8);
        run(&mut tr, 0.3);
        tr.note_on(64, 0.8);
        assert!(rms(&run(&mut tr, 0.01)) < SILENT);
    }

    #[test]
    fn lfo_to_filter_moves_brightness() {
        let p = TrackParams { lfo_wave: LfoWave::Square, lfo_filter: 1.0, lfo_sync: LfoSync::Quarter, ..TrackParams::default() };
        let mut tr = shaped(Lead, preset(Lead, "Saw Lead"), p);
        tr.note_on(60, 0.8);
        render(&mut tr, 0.1);
        tr.sync_lfo(Some(0.0));
        let up = brightness(&render(&mut tr, 0.02));
        tr.sync_lfo(Some(48.0));
        let down = brightness(&render(&mut tr, 0.02));
        assert!(up > down, "{up} {down}");
    }

    #[test]
    fn preset_change_keeps_knob_positions() {
        let dark = TrackParams { cutoff: 0.0, ..TrackParams::default() };
        let mut changed = shaped(Lead, 0, dark);
        changed.set_preset(1);
        let mut fresh = SynthTrack::new(Lead, SR);
        fresh.set_preset(1);
        fresh.set_tempo(120.0);
        fresh.set_params(&dark);
        changed.note_on(60, 0.8);
        fresh.note_on(60, 0.8);
        assert_eq!(run(&mut changed, 0.2), run(&mut fresh, 0.2));
    }

    #[test]
    fn extreme_modulation_stays_finite() {
        let up = TrackParams {
            env_pitch: 1.0,
            env_filter: 1.0,
            lfo_pitch: 1.0,
            lfo_filter: 1.0,
            lfo_volume: 1.0,
            lfo_rate: 1.0,
            resonance: 1.0,
            cutoff: 1.0,
            sustain: 1.0,
            ..TrackParams::default()
        };
        let down = TrackParams { env_pitch: -1.0, env_filter: -1.0, resonance: 0.0, cutoff: 0.0, ..up };
        for t in [Chords, Lead, Bass] {
            for idx in 0..library().len() {
                for (params, pitch) in [(up, 127), (down, 0)] {
                    let mut tr = shaped(t, idx, params);
                    tr.note_on(pitch, 1.0);
                    let s = run(&mut tr, 0.5);
                    let name = library()[idx].name;
                    assert!(s.iter().all(|x| x.is_finite()), "{name} pitch {pitch}");
                    assert!(peak(&s) < 8.0, "{name} pitch {pitch}: peak {}", peak(&s));
                }
            }
        }
    }

    #[test]
    fn lfo_jumps_never_click() {
        let sub = preset(Bass, "Sub Bass");
        for wave in [LfoWave::Square, LfoWave::Saw, LfoWave::SampleHold] {
            let p = TrackParams { lfo_wave: wave, lfo_volume: 1.0, lfo_rate: 0.6, ..TrackParams::default() };
            let s = play(Bass, sub, p, 1.0);
            let step = s.windows(2).fold(0.0f32, |m, w| m.max((w[1] - w[0]).abs()));
            assert!(step <= 0.02, "{wave:?}: largest step {step}");
        }
    }

    #[test]
    fn any_track_can_load_any_sound_and_keeps_its_voicing() {
        let mut tr = SynthTrack::new(Lead, SR);
        tr.set_preset(index_of(Lead, "Warm Pad"));
        tr.note_on(60, 0.8);
        tr.note_on(64, 0.8);
        assert_eq!(tr.active_voices(), 1);
        assert!(peak(&render(&mut tr, 0.5)) > 0.01);
    }

    fn analog(a: Analog) -> SynthPreset {
        SynthPreset { engine: Engine::Analog(a), ..BASE }
    }

    /// Plays `pitches` on a Chords track with default knobs; the left and right sides.
    fn held_stereo(sound: SynthPreset, pitches: &[u8], secs: f32) -> (Vec<f32>, Vec<f32>) {
        let mut tr = SynthTrack::new(Chords, SR);
        tr.set_sound(sound);
        for &p in pitches {
            tr.note_on(p, 0.8);
        }
        render_stereo(&mut tr, secs).into_iter().unzip()
    }

    fn held_mid(sound: SynthPreset, pitches: &[u8], secs: f32) -> Vec<f32> {
        let (l, r) = held_stereo(sound, pitches, secs);
        l.iter().zip(&r).map(|(a, b)| 0.5 * (a + b)).collect()
    }

    /// RMS of the difference between two renders.
    fn differ(a: &[f32], b: &[f32]) -> f32 {
        let d: Vec<f32> = a.iter().zip(b).map(|(x, y)| x - y).collect();
        rms(&d)
    }

    #[test]
    fn unison_spreads_copies_across_left_and_right() {
        let wide = analog(Analog { unison: 5, unison_detune_cents: 20.0, width: 1.0, ..BASE_ANALOG });
        let narrow = analog(Analog {
            width: 0.0,
            ..match wide.engine {
                Engine::Analog(a) => a,
                _ => unreachable!(),
            }
        });
        let (l, r) = held_stereo(wide, &[60], 0.5);
        assert!(differ(&l, &r) > 0.05 * rms(&l));
        let (l, r) = held_stereo(narrow, &[60], 0.5);
        assert_eq!(l, r);
    }

    #[test]
    fn unison_keeps_about_the_same_loudness() {
        let one = held_mid(analog(BASE_ANALOG), &[60], 0.5);
        let seven = held_mid(analog(Analog { unison: 7, unison_detune_cents: 25.0, ..BASE_ANALOG }), &[60], 0.5);
        let db = 20.0 * (rms(&seven) / rms(&one)).log10();
        assert!(db.abs() < 3.0, "{db} dB");
    }

    #[test]
    fn pitch_drop_starts_high_and_lands_on_the_note() {
        let s = SynthPreset {
            pitch_drop: PitchDrop { semitones: 12.0, time: 0.1 },
            ..analog(Analog { osc1: Wave::Sine, osc_mix: 0.0, ..BASE_ANALOG })
        };
        let mid = held_mid(s, &[57], 0.5); // A3 = 220 Hz
        let hz = |a: f32, b: f32| zero_crossings(&mid[(a * SR) as usize..(b * SR) as usize]) as f32 / 2.0 / (b - a);
        assert!(hz(0.0, 0.01) > 1.5 * hz(0.3, 0.4));
        assert!((hz(0.3, 0.4) - 220.0).abs() < 7.0);
    }

    #[test]
    fn switching_sound_mid_chord_stays_finite_and_bounded() {
        let mut tr = SynthTrack::new(Chords, SR);
        tr.set_sound(analog(Analog { unison: 7, unison_detune_cents: 30.0, width: 1.0, ..BASE_ANALOG }));
        for i in 0..8 {
            tr.note_on(48 + 3 * i, 1.0);
        }
        let before = render_stereo(&mut tr, 0.2);
        assert!(before.iter().all(|(l, r)| l.is_finite() && r.is_finite() && l.abs() <= 1.5 && r.abs() <= 1.5));
        tr.set_preset(index_of(Bass, "Sub Bass"));
        let after = render_stereo(&mut tr, 0.5);
        // Eight bass notes stacked on Chords are louder than a pad even played fresh (see the
        // full-chord test), so the switch is held to the same chord started on Sub Bass.
        let mut fresh = SynthTrack::new(Chords, SR);
        fresh.set_preset(index_of(Bass, "Sub Bass"));
        for i in 0..8 {
            fresh.note_on(48 + 3 * i, 1.0);
        }
        let side_peak = |s: &[(f32, f32)]| s.iter().fold(0.0f32, |m, (l, r)| m.max(l.abs()).max(r.abs()));
        let fresh_peak = side_peak(&render_stereo(&mut fresh, 0.5));
        assert!(after.iter().all(|(l, r)| l.is_finite() && r.is_finite()));
        assert!(side_peak(&after) <= 1.25 * fresh_peak, "{} vs {fresh_peak}", side_peak(&after));
    }

    #[test]
    fn switching_to_a_unison_sound_mid_chord_stays_near_a_fresh_start() {
        // A chord started on a 1-copy sound, switched to a 7-copy one: the copies that never ran
        // must not all start in step, or they add up to a burst several times too loud.
        let side_peak = |s: &[(f32, f32)]| s.iter().fold(0.0f32, |m, (l, r)| m.max(l.abs()).max(r.abs()));
        let mut tr = SynthTrack::new(Chords, SR);
        tr.set_preset(index_of(Chords, "Organ"));
        for i in 0..8 {
            tr.note_on(48 + 3 * i, 0.8);
        }
        render_stereo(&mut tr, 0.3);
        tr.set_preset(index_of(Chords, "Supersaw Pad"));
        let after = render_stereo(&mut tr, 2.0);
        let mut fresh = SynthTrack::new(Chords, SR);
        fresh.set_preset(index_of(Chords, "Supersaw Pad"));
        for i in 0..8 {
            fresh.note_on(48 + 3 * i, 0.8);
        }
        let fresh = render_stereo(&mut fresh, 2.0);
        // Peaks of randomly placed copies vary by about ±10% from one chord to the next, so the
        // level is compared by power; the peak cap only catches a burst. The 1-copy sound's full
        // sustain carrying into the pad's attack accounts for about +1 dB.
        let power = |s: &[(f32, f32)]| (s.iter().map(|(l, r)| 0.5 * (l * l + r * r)).sum::<f32>() / s.len() as f32).sqrt();
        assert!(power(&after) <= 1.25 * power(&fresh), "{} vs {}", power(&after), power(&fresh));
        assert!(side_peak(&after) <= 1.5 * side_peak(&fresh), "{} vs {}", side_peak(&after), side_peak(&fresh));
    }

    fn fm(f: Fm) -> SynthPreset {
        SynthPreset { engine: Engine::Fm(f), cutoff_hz: 12_000.0, ..BASE }
    }

    const LOUD_FM: Fm = Fm { ratios: [2.0, 3.0, 0.5], levels: [1.0, 1.0, 1.0], amount: 5.0, feedback: 1.0, ..BASE_FM };

    #[test]
    fn every_algorithm_stays_finite_and_bounded() {
        for algorithm in 1..=8 {
            let (l, r) = held_stereo(fm(Fm { algorithm, ..LOUD_FM }), &[48, 55, 60, 64], 1.0);
            assert!(l.iter().chain(&r).all(|x| x.is_finite() && x.abs() <= 1.5), "algorithm {algorithm}");
            assert!(rms(&l) > 0.01, "algorithm {algorithm}");
        }
    }

    #[test]
    fn the_algorithms_sound_different() {
        let prints: Vec<[f64; 3]> =
            (1..=8).map(|algorithm| fingerprint(&held_mid(fm(Fm { algorithm, ..LOUD_FM }), &[60], 0.3))).collect();
        for i in 0..8 {
            for j in i + 1..8 {
                assert!(prints[i] != prints[j], "{} and {}", i + 1, j + 1);
            }
        }
    }

    #[test]
    fn feedback_makes_a_brighter_sound() {
        let plain = held_mid(fm(BASE_FM), &[60], 0.3);
        let fed = held_mid(fm(Fm { feedback: 0.8, ..BASE_FM }), &[60], 0.3);
        assert!(brightness(&fed) > brightness(&plain));
    }

    #[test]
    fn stereo_detune_spreads_an_fm_sound() {
        let (l, r) = held_stereo(fm(Fm { stereo_detune_cents: 12.0, ..BASE_FM }), &[60], 0.5);
        assert!(differ(&l, &r) > 0.05 * rms(&l));
        let (l, r) = held_stereo(fm(BASE_FM), &[60], 0.5);
        assert_eq!(l, r);
    }

    /// One note (48 for bass sounds, 60 otherwise) of library sound `sound` on a Chords track
    /// with `params`; left and right interleaved.
    fn held_with(sound: usize, params: TrackParams, secs: f32) -> Vec<f32> {
        let mut tr = SynthTrack::new(Chords, SR);
        tr.set_preset(sound);
        tr.set_params(&params);
        tr.note_on(if library()[sound].kind == Kind::Bass { 48 } else { 60 }, 0.8);
        render_stereo(&mut tr, secs).into_iter().flat_map(|(l, r)| [l, r]).collect()
    }

    /// An 8-note chord of `idx` on a Chords track, as per-side samples like `held_with`. With
    /// `after_others`, the track has first played a unison pad and an FM bell, so every voice's
    /// oscillators sit wherever those sounds left them.
    fn chord_of(idx: usize, after_others: bool) -> Vec<f32> {
        let mut tr = SynthTrack::new(Chords, SR);
        for other in if after_others { ["Warm Pad", "Big Bell"].as_slice() } else { &[] } {
            tr.set_preset(index_of(Chords, other));
            for i in 0..8 {
                tr.note_on(48 + 3 * i, 0.8);
            }
            render_stereo(&mut tr, 1.0);
            for i in 0..8 {
                tr.note_off(48 + 3 * i);
            }
            render_stereo(&mut tr, 6.0);
        }
        assert_eq!(tr.active_voices(), 0);
        tr.set_preset(idx);
        for i in 0..8 {
            tr.note_on(36 + 3 * i, 0.8);
        }
        render_stereo(&mut tr, 0.5).into_iter().flat_map(|(l, r)| [l, r]).collect()
    }

    #[test]
    fn every_sound_is_as_loud_after_other_sounds_have_played() {
        let mut off = vec![];
        for (idx, sound) in library().iter().enumerate() {
            // Unison copies start at fresh random places on every note from silence, whatever
            // came before; one chord's level just varies with the draw.
            if matches!(sound.engine, Engine::Analog(a) if a.unison > 1) {
                continue;
            }
            let db = 20.0 * (rms(&chord_of(idx, true)) / rms(&chord_of(idx, false))).log10();
            if db.abs() > 1.5 {
                off.push(format!("{} {db:+.1} dB", sound.name));
            }
        }
        assert!(off.is_empty(), "{off:?}");
    }

    #[test]
    fn no_engine_knob_swings_a_sound_by_more_than_8_db() {
        let mut off = vec![];
        for (idx, sound) in library().iter().enumerate() {
            let centre = rms(&held_with(idx, TrackParams::default(), 0.5));
            for knob in 0..3 {
                for v in [0.0, 1.0] {
                    let mut p = TrackParams::default();
                    p.engine[knob] = v;
                    let db = 20.0 * (rms(&held_with(idx, p, 0.5)) / centre).log10();
                    println!("SWING {:<14} knob {knob} at {v}: {db:+.1}", sound.name);
                    if db.abs() > 8.0 {
                        off.push(format!("{} knob {knob} at {v}: {db:+.1} dB", sound.name));
                    }
                }
            }
        }
        assert!(off.is_empty(), "{off:?}");
    }

    #[test]
    fn every_engine_knob_changes_every_sound() {
        for (idx, sound) in library().iter().enumerate() {
            for knob in 0..3 {
                let at = |v| {
                    let mut p = TrackParams::default();
                    p.engine[knob] = v;
                    held_with(idx, p, 0.5)
                };
                let (low, high) = (at(0.1), at(0.9));
                assert!(differ(&low, &high) > 0.02 * rms(&low).max(rms(&high)), "{} knob {knob}", sound.name);
            }
        }
    }

    #[test]
    fn both_halves_of_shape_and_detune_or_ratio_change_every_sound() {
        // Width and Feedback are left out: a sound made mono or with no feedback is at the floor,
        // so left of centre has nowhere to go.
        let mut dead = vec![];
        for (idx, sound) in library().iter().enumerate() {
            let centre = held_with(idx, TrackParams::default(), 0.5);
            for knob in 0..2 {
                for v in [0.0, 1.0] {
                    let mut p = TrackParams::default();
                    p.engine[knob] = v;
                    let moved = held_with(idx, p, 0.5);
                    if differ(&centre, &moved) <= 0.02 * rms(&centre).max(rms(&moved)) {
                        dead.push(format!("{} knob {knob} at {v}", sound.name));
                    }
                }
            }
        }
        assert!(dead.is_empty(), "{dead:?}");
    }

    #[test]
    fn turning_shape_or_width_glides_instead_of_clicking() {
        // Sine against triangle, so the only jumps in the output are the ones a knob makes.
        let smooth = analog(Analog { osc1: Wave::Sine, osc2: Wave::Triangle, osc_mix: 0.5, ..BASE_ANALOG });
        let biggest_step = |s: &[f32]| s.windows(2).fold(0.0f32, |m, w| m.max((w[1] - w[0]).abs()));
        for knob in [0, 2] {
            let mut tr = SynthTrack::new(Lead, SR);
            tr.set_sound(SynthPreset { cutoff_hz: 18_000.0, ..smooth });
            tr.note_on(48, 1.0);
            let before: Vec<f32> = render_stereo(&mut tr, 0.5).into_iter().map(|(l, _)| l).collect();
            let mut p = TrackParams::default();
            p.engine[knob] = 1.0;
            tr.set_params(&p);
            let after: Vec<f32> = render_stereo(&mut tr, 0.05).into_iter().map(|(l, _)| l).collect();
            let steady = biggest_step(&before[before.len() / 2..]);
            let across = [&before[before.len() - 100..], &after[..]].concat();
            assert!(biggest_step(&across) <= 2.0 * steady, "knob {knob}: {} vs {steady}", biggest_step(&across));
        }
    }

    #[test]
    fn lfo_to_shape_sweeps_the_pulse_width() {
        let pulse = analog(Analog { osc1: Wave::Pulse, osc_mix: 0.0, ..BASE_ANALOG });
        let mut tr = SynthTrack::new(Lead, SR);
        tr.set_sound(SynthPreset { cutoff_hz: 18_000.0, ..pulse });
        // Rate 0.3 is about half a cycle a second: a slow sweep across the windows below.
        tr.set_params(&TrackParams { lfo_shape: 1.0, lfo_rate: 0.3, ..TrackParams::default() });
        tr.note_on(45, 1.0);
        let s = render(&mut tr, 1.0);
        let duty = |a: f32| {
            let w = &s[(a * SR) as usize..((a + 0.05) * SR) as usize];
            w.iter().filter(|x| **x > 0.0).count() as f32 / w.len() as f32
        };
        let (lo, hi) =
            [0.1, 0.2, 0.3, 0.4, 0.5, 0.6].iter().map(|a| duty(*a)).fold((1.0f32, 0.0f32), |(l, h), d| (l.min(d), h.max(d)));
        assert!(hi - lo > 0.1, "duty {lo}..{hi}");
    }

    #[test]
    fn env_to_shape_moves_with_each_note() {
        let e_piano = index_of(Chords, "E-Piano");
        let up = held_with(e_piano, TrackParams { env_shape: 1.0, ..TrackParams::default() }, 0.2);
        let down = held_with(e_piano, TrackParams { env_shape: -1.0, ..TrackParams::default() }, 0.2);
        assert!(brightness(&up) > brightness(&down));
    }

    #[test]
    fn extreme_knobs_and_full_modulation_stay_finite_and_audible() {
        for (idx, sound) in library().iter().enumerate() {
            for v in [0.0, 1.0] {
                for env_shape in [-1.0, 1.0] {
                    let p = TrackParams { engine: [v; 3], env_shape, lfo_shape: 1.0, lfo_rate: 1.0, ..TrackParams::default() };
                    let s = held_with(idx, p, 0.5);
                    assert!(s.iter().all(|x| x.is_finite() && x.abs() <= 1.5), "{} {v} {env_shape}", sound.name);
                    assert!(rms(&s) > 1e-3, "{} {v} {env_shape}", sound.name);
                }
            }
        }
    }

    /// One note held for 1 s on a Chords track: 48 for bass sounds, 60 otherwise. (left, right).
    fn one_note(idx: usize) -> (Vec<f32>, Vec<f32>) {
        let mut tr = SynthTrack::new(Chords, SR);
        tr.set_preset(idx);
        tr.note_on(if library()[idx].kind == Kind::Bass { 48 } else { 60 }, 0.8);
        render_stereo(&mut tr, 1.0).into_iter().unzip()
    }

    #[test]
    fn every_sound_is_about_as_loud() {
        let level = |idx| {
            let (l, r) = one_note(idx);
            let mid: Vec<f32> = l.iter().zip(&r).map(|(a, b)| 0.5 * (a + b)).collect();
            rms(&mid[..(0.5 * SR) as usize])
        };
        let levels: Vec<f32> = (0..library().len()).map(level).collect();
        let mut sorted = levels.clone();
        sorted.sort_by(f32::total_cmp);
        let median = sorted[sorted.len() / 2];
        for (idx, l) in levels.into_iter().enumerate() {
            let db = 20.0 * (l / median).log10();
            assert!(db.abs() <= 4.0, "{} is {db:.1} dB from the median", library()[idx].name);
        }
    }

    #[test]
    fn every_bass_sound_carries_on_laptop_speakers() {
        // The Bass track plays from C2 (65 Hz) by default, and laptop speakers play little of a
        // pure sine that low. Each bass sound needs enough overtones to land within 6 dB of the
        // middle bass sound there.
        let levels: Vec<(&str, f32)> = library()
            .iter()
            .enumerate()
            .filter(|(_, p)| p.kind == Kind::Bass)
            .map(|(idx, p)| {
                let mut tr = SynthTrack::new(Bass, SR);
                tr.set_preset(idx);
                tr.note_on(36, 0.8);
                (p.name, laptop_speaker_db(&render(&mut tr, 0.5), SR))
            })
            .collect();
        let mut sorted: Vec<f32> = levels.iter().map(|(_, db)| *db).collect();
        sorted.sort_by(f32::total_cmp);
        let median = sorted[sorted.len() / 2];
        let quiet: Vec<String> = levels
            .iter()
            .filter(|(_, db)| *db < median - 6.0)
            .map(|(name, db)| format!("{name} {:+.1} dB", db - median))
            .collect();
        assert!(quiet.is_empty(), "too quiet on laptop speakers: {quiet:?}");
    }

    #[test]
    fn pads_supersaws_and_stabs_come_out_wide() {
        for p in library() {
            if p.kind != Kind::Pad && !["Supersaw Lead", "Rave Stab"].contains(&p.name) {
                continue;
            }
            let (l, r) = held_stereo(*p, &[48, 55, 60, 64], 1.0);
            let (l, r) = (&l[(0.5 * SR) as usize..], &r[(0.5 * SR) as usize..]);
            let mid: Vec<f32> = l.iter().zip(r).map(|(a, b)| 0.5 * (a + b)).collect();
            let side: Vec<f32> = l.iter().zip(r).map(|(a, b)| 0.5 * (a - b)).collect();
            assert!(rms(&side) > 0.15 * rms(&mid), "{} is too narrow", p.name);
        }
    }

    /// Share of samples above zero in each 50 ms window.
    fn duty_per_window(s: &[f32]) -> Vec<f32> {
        s.chunks_exact(2_400).map(|w| w.iter().filter(|x| **x > 0.0).count() as f32 / w.len() as f32).collect()
    }

    /// A plain analog sound with the filter wide open, so the oscillators are heard as they are.
    fn open(a: Analog) -> SynthPreset {
        SynthPreset { engine: Engine::Analog(a), cutoff_hz: 18_000.0, filter_env_hz: 0.0, ..BASE }
    }

    #[test]
    fn square_sub_adds_a_square_an_octave_down() {
        let sine_sub = open(Analog { osc1: Wave::Sine, sub_level: 1.0, ..BASE_ANALOG });
        let square_sub = open(Analog { osc1: Wave::Sine, sub_level: 1.0, sub_wave: Wave::Square, ..BASE_ANALOG });
        let (sine, square) = (held_mid(sine_sub, &[48], 0.5), held_mid(square_sub, &[48], 0.5));
        assert!(brightness(&square) > 1.5 * brightness(&sine), "{} vs {}", brightness(&square), brightness(&sine));
    }

    fn pulse_with_pwm(depth: f32) -> SynthPreset {
        open(Analog { osc1: Wave::Pulse, pwm: Pwm { rate_hz: 2.0, depth }, ..BASE_ANALOG })
    }

    #[test]
    fn pwm_moves_the_pulse_width_over_time() {
        let spread = |s: Vec<f32>| {
            let d = duty_per_window(&s[2_400..]);
            d.iter().cloned().fold(0.0, f32::max) - d.iter().cloned().fold(1.0, f32::min)
        };
        assert!(spread(held_mid(pulse_with_pwm(0.3), &[60], 1.0)) > 0.3);
        assert!(spread(held_mid(pulse_with_pwm(0.0), &[60], 1.0)) < 0.05);
    }

    #[test]
    fn pwm_at_the_edges_stays_bounded_and_centred() {
        let edge = open(Analog {
            osc1: Wave::Pulse,
            pulse_width: 0.9,
            pwm: Pwm { rate_hz: 6.0, depth: 0.45 },
            ..BASE_ANALOG
        });
        let s = held_mid(edge, &[60], 1.0);
        assert!(s.iter().all(|x| x.is_finite() && x.abs() <= 1.5));
        let mean = s.iter().sum::<f32>() / s.len() as f32;
        assert!(mean.abs() < 0.01, "{mean}");
    }

    #[test]
    fn pwm_starts_each_note_somewhere_new() {
        let mut tr = SynthTrack::new(Chords, SR);
        tr.set_sound(pulse_with_pwm(0.3));
        let mut first_duty = || {
            tr.note_on(60, 0.8);
            let s = render(&mut tr, 0.2);
            tr.all_off();
            render(&mut tr, 1.0);
            duty_per_window(&s)[0]
        };
        let (a, b) = (first_duty(), first_duty());
        assert!((a - b).abs() > 0.05, "{a} vs {b}");
    }

    /// Osc 2 alone, `semitones` above osc 1, restarted by osc 1 every cycle.
    fn sync_saws(semitones: f32) -> Analog {
        Analog { osc2_semitones: semitones, osc_mix: 1.0, sync: true, ..BASE_ANALOG }
    }

    /// How alike `s` is to itself `lag` samples later: 1 when it repeats exactly.
    fn self_similarity(s: &[f32], lag: usize) -> f32 {
        let (a, b) = (&s[..s.len() - lag], &s[lag..]);
        let dot: f32 = a.iter().zip(b).map(|(x, y)| x * y).sum();
        dot / (rms(a) * rms(b) * a.len() as f32)
    }

    #[test]
    fn sync_locks_osc2_to_osc1s_period() {
        // Note 48 is 130.81 Hz; osc 2 is a fifth up. Synced, the output repeats at osc 1's period.
        let lag = (SR / 130.813).round() as usize;
        let synced = held_mid(open(sync_saws(7.0)), &[48], 0.3);
        let free = held_mid(open(Analog { sync: false, ..sync_saws(7.0) }), &[48], 0.3);
        assert!(self_similarity(&synced[4_800..], lag) > 0.9);
        assert!(self_similarity(&free[4_800..], lag) < 0.5);
    }

    #[test]
    fn envelope_raises_osc2_pitch() {
        // A sine on osc 2 alone, pushed up an octave by an envelope that falls to 0 within 0.3 s.
        let sound = SynthPreset {
            filter_env: env(0.0, 0.3, 0.0, 0.1),
            ..open(Analog { osc2: Wave::Sine, osc_mix: 1.0, osc2_env_semitones: 12.0, ..BASE_ANALOG })
        };
        let s = held_mid(sound, &[60], 0.6);
        let (early, late) = (zero_crossings(&s[..1_440]), zero_crossings(&s[24_000..25_440]));
        assert!(early as f32 > 1.6 * late as f32, "{early} vs {late}");
    }

    #[test]
    fn sync_stays_bounded_at_the_top_of_the_range() {
        let top = open(Analog { osc2_env_semitones: 12.0, ..sync_saws(24.0) });
        let s = held_mid(top, &[108], 0.5);
        assert!(s.iter().all(|x| x.is_finite() && x.abs() <= 1.5));
    }

    #[test]
    fn punchy_leads_snap_open() {
        // Brighter in the first 50 ms than at 400 ms: the filter snaps open, then falls back.
        for name in ["Saw Lead", "Mini Lead", "101 Lead", "G-Funk Lead", "Trap Lead"] {
            let idx = index_of(Lead, name);
            assert_eq!(library()[idx].name, name, "{name} is missing");
            let mut tr = SynthTrack::new(Lead, SR);
            tr.set_preset(idx);
            tr.note_on(72, 0.8);
            let s = render(&mut tr, 0.5);
            let snap = brightness(&s[..2_400]) / brightness(&s[19_200..21_600]);
            assert!(snap >= 1.3, "{name} snaps by only {snap:.2}");
        }
    }

    #[test]
    fn no_sound_has_a_dc_offset() {
        for idx in 0..library().len() {
            let (l, r) = one_note(idx);
            let mean = l.iter().chain(&r).sum::<f32>() / (l.len() + r.len()) as f32;
            assert!(mean.abs() < 0.01, "{}: {mean}", library()[idx].name);
        }
    }
}
