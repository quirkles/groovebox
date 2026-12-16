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
    amp_env: AdsrParams,
    knobs: TrackParams,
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
            amp_env: preset.amp_env,
            knobs: TrackParams::default(),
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
        self.lfo_hz = lfo_hz(k.lfo_sync, k.lfo_rate, self.bpm);
        if self.active_voices() == 0 {
            // Nothing is sounding, so there's nothing to click: go straight there.
            self.cutoff = Smoothed::new(cutoff, SMOOTH_S, self.sample_rate);
            self.resonance = Smoothed::new(q, SMOOTH_S, self.sample_rate);
        } else {
            self.cutoff.set(cutoff);
            self.resonance.set(q);
        }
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
        };
        let (preset, sr) = (&self.preset, self.sample_rate);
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
    use super::super::presets::Kind;
    use crate::audio::test_util::{brightness, zero_crossings};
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

    #[allow(dead_code)]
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

    fn pinned_render(t: TrackId, idx: usize) -> Vec<f32> {
        let mut tr = SynthTrack::new(t, PIN_SR);
        tr.set_preset(idx);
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
        // Each sound on the track it was made for: the first five on Chords, then four each on Lead and Bass.
        for (i, (name, _)) in EXPECTED.iter().enumerate() {
            let t = if i < 5 { Chords } else if i < 9 { Lead } else { Bass };
            let f = crate::audio::test_util::fingerprint(&pinned_render(t, index_of(t, name)));
            println!("        (\"{}\", [{:?}, {:?}, {:?}]),", name, f[0], f[1], f[2]);
            got.push((*name, f));
        }
        assert_eq!(got.len(), EXPECTED.len(), "paste the printed lines into EXPECTED");
        for ((name, f), (exp_name, exp)) in got.iter().zip(EXPECTED) {
            assert_eq!(name, exp_name);
            for (a, b) in f.iter().zip(exp) {
                assert!((a - b).abs() <= 1e-6 * b.abs().max(1.0), "{name}: {f:?} vs {exp:?}");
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
}
