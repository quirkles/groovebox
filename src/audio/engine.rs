//! Everything the audio thread owns, and the render loop the audio callback runs.
//!
//! `Engine::new` allocates all of it up front; `render` never allocates, frees or locks.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use fundsp::prelude32::{AudioUnit, limiter_stereo, reverb_stereo};

use super::drums::DrumTrack;
use super::dsp::chorus::StereoChorus;
use super::dsp::delay::{StereoDelay, delay_samples};
use super::dsp::filter::TrackFilter;
use super::dsp::insert::Insert;
use super::dsp::smooth::Smoothed;
use super::metronome::Metronome;
use super::params::{FilterMode, filter_mode, pan_gains, volume_gain};
use super::protocol::{AudioCommand, AudioEvent};
use super::sequencer::{Scheduled, SeqEvent, Sequencer};
use super::synth::SynthTrack;
use crate::project::{GlobalFx, Pattern, TrackId, TrackParams, silenced};
use crate::record::RawPlay;

/// The limiter looks this far ahead, which delays everything by the same amount.
pub const LIMITER_LOOKAHEAD_S: f32 = 0.001;

/// How much of the delay's output also goes into the reverb.
const DELAY_INTO_REVERB: f32 = 0.3;

/// Volume, pan and send moves glide over about this long, so they never click.
const LEVEL_SMOOTH_S: f32 = 0.01;

/// A track's volume, pan and send knobs, smoothed.
struct TrackLevels {
    volume: Smoothed,
    pan: Smoothed,
    reverb: Smoothed,
    delay: Smoothed,
    chorus: Smoothed,
}

impl TrackLevels {
    fn new(p: &TrackParams, sample_rate: f32) -> Self {
        let s = |v| Smoothed::new(v, LEVEL_SMOOTH_S, sample_rate);
        TrackLevels {
            volume: s(p.volume),
            pan: s(p.pan),
            reverb: s(p.reverb),
            delay: s(p.delay),
            chorus: s(p.chorus),
        }
    }

    fn set(&mut self, p: &TrackParams) {
        self.volume.set(p.volume);
        self.pan.set(p.pan);
        self.reverb.set(p.reverb);
        self.delay.set(p.delay);
        self.chorus.set(p.chorus);
    }
}

pub struct Engine {
    sample_rate: f32,
    commands: rtrb::Consumer<AudioCommand>,
    events: rtrb::Producer<AudioEvent>,
    playhead: Arc<AtomicU64>,
    seq: Sequencer,
    patterns: [Box<Pattern>; 4],
    params: [TrackParams; 4],
    /// Muted, or soloed out; worked out once per block.
    silenced: [bool; 4],
    filter_modes: [FilterMode; 4],
    synths: [SynthTrack; 3],
    drums: DrumTrack,
    click: Metronome,
    /// Left and right of each track.
    filters: [[TrackFilter; 2]; 4],
    inserts: [[Insert; 2]; 4],
    levels: [TrackLevels; 4],
    chorus: StereoChorus,
    delay: StereoDelay,
    reverb: Box<dyn AudioUnit>,
    limiter: Box<dyn AudioUnit>,
    fx: GlobalFx,
    bpm: f32,
    recording: bool,
    metronome: bool,
    scratch: Vec<Scheduled>,
}

impl Engine {
    pub fn new(
        sample_rate: f32,
        commands: rtrb::Consumer<AudioCommand>,
        events: rtrb::Producer<AudioEvent>,
        playhead: Arc<AtomicU64>,
    ) -> Self {
        let mut reverb: Box<dyn AudioUnit> = Box::new(reverb_stereo(20.0, 2.5, 0.5));
        let mut limiter: Box<dyn AudioUnit> = Box::new(limiter_stereo(LIMITER_LOOKAHEAD_S, 0.1));
        for unit in [&mut reverb, &mut limiter] {
            unit.set_sample_rate(sample_rate as f64);
            unit.allocate();
        }
        let params = [TrackParams::default(); 4];
        let mut seq = Sequencer::new(sample_rate);
        seq.set_tempo(120.0);
        Engine {
            sample_rate,
            commands,
            events,
            playhead,
            seq,
            patterns: [(); 4].map(|_| Box::default()),
            params,
            silenced: silenced(&params),
            filter_modes: params.map(|p| filter_mode(p.filter)),
            synths: [TrackId::Chords, TrackId::Lead, TrackId::Bass].map(|t| SynthTrack::new(t, sample_rate)),
            drums: DrumTrack::new(sample_rate),
            click: Metronome::new(sample_rate),
            filters: [[TrackFilter::default(); 2]; 4],
            inserts: [(); 4].map(|_| [Insert::new(sample_rate), Insert::new(sample_rate)]),
            levels: params.map(|p| TrackLevels::new(&p, sample_rate)),
            chorus: StereoChorus::new(sample_rate),
            delay: StereoDelay::new(sample_rate),
            reverb,
            limiter,
            fx: GlobalFx::default(),
            bpm: 120.0,
            recording: false,
            metronome: false,
            scratch: Vec::with_capacity(512),
        }
    }

    /// Fills `out` (interleaved, `channels` wide). Channels past the first two stay silent.
    pub fn render(&mut self, out: &mut [f32], channels: usize) {
        if channels == 0 {
            return;
        }
        self.drain_commands();

        let frames = out.len() / channels;
        // Beat-synced LFOs line up with where the transport is at the start of this block.
        let tick = self.seq.is_playing().then(|| self.seq.abs_tick());
        for s in &mut self.synths {
            s.sync_lfo(tick);
        }
        self.scratch.clear();
        self.silenced = silenced(&self.params);
        self.seq.advance(frames, &self.patterns, self.silenced, self.metronome, &mut self.scratch);

        let delay_len = delay_samples(self.fx.delay_time, self.bpm, self.sample_rate);
        let mut next = 0;
        for (i, frame) in out.chunks_exact_mut(channels).enumerate() {
            while let Some(&(offset, ev)) = self.scratch.get(next)
                && offset <= i
            {
                self.apply(ev);
                next += 1;
            }
            let (l, r) = self.mix_frame(delay_len);
            if channels == 1 {
                frame[0] = 0.5 * (l + r);
            } else {
                frame[0] = l;
                frame[1] = r;
                frame[2..].fill(0.0);
            }
        }
        self.playhead.store(self.seq.abs_tick().to_bits(), Ordering::Relaxed);
    }

    fn drain_commands(&mut self) {
        while let Ok(cmd) = self.commands.pop() {
            match cmd {
                AudioCommand::NoteOn { track, pitch, velocity, key_time } => {
                    if let Some(t) = key_time {
                        let queue_ms = t.elapsed().as_secs_f32() * 1_000.0;
                        let _ = self.events.push(AudioEvent::LatencySample { queue_ms });
                    }
                    self.note_on(track, pitch, velocity);
                    self.report(track, pitch, true);
                }
                AudioCommand::NoteOff { track, pitch } => {
                    self.note_off(track, pitch);
                    self.report(track, pitch, false);
                }
                AudioCommand::AllLiveNotesOff => {
                    for s in &mut self.synths {
                        s.all_off();
                    }
                    self.drums.all_off();
                }
                AudioCommand::Play { count_in } => self.seq.play(count_in),
                AudioCommand::Stop => {
                    self.scratch.clear();
                    self.seq.stop(&mut self.scratch);
                    for i in 0..self.scratch.len() {
                        let ev = self.scratch[i].1;
                        self.apply(ev);
                    }
                    self.scratch.clear();
                }
                AudioCommand::SetRecording(on) => self.recording = on,
                AudioCommand::SetMetronome(on) => self.metronome = on,
                AudioCommand::SetPattern { track, pattern } => {
                    let old = std::mem::replace(&mut self.patterns[track.index()], pattern);
                    // Never free on the audio thread: hand the box back, or leak it if the queue is full.
                    if let Err(rtrb::PushError::Full(garbage)) = self.events.push(AudioEvent::Garbage(old)) {
                        std::mem::forget(garbage);
                    }
                }
                AudioCommand::SetLoopTicks(ticks) => self.seq.set_loop_ticks(ticks),
                AudioCommand::SetTempo(bpm) => {
                    self.bpm = bpm;
                    self.seq.set_tempo(bpm);
                    for s in &mut self.synths {
                        s.set_tempo(bpm);
                    }
                }
                AudioCommand::SetSwing(swing) => self.seq.set_swing(swing),
                AudioCommand::SetTrackParams { track, params } => {
                    let i = track.index();
                    self.params[i] = params;
                    self.filter_modes[i] = filter_mode(params.filter);
                    for insert in &mut self.inserts[i] {
                        insert.set(params.insert, params.active_insert_knobs(), params.insert_mix);
                    }
                    self.levels[i].set(&params);
                    match track {
                        TrackId::Drums => self.drums.set_shape(params.tune, params.decay),
                        _ => self.synths[i].set_params(&params),
                    }
                }
                AudioCommand::SetPreset { track, preset } => match track {
                    TrackId::Drums => self.drums.set_kit(preset),
                    _ => self.synths[track.index()].set_preset(preset),
                },
                AudioCommand::SetGlobalFx(fx) => self.fx = fx,
            }
        }
    }

    /// While recording and playing, tells the UI what was played and when.
    fn report(&mut self, track: TrackId, pitch: u8, on: bool) {
        if self.recording && self.seq.is_playing() {
            let abs_tick = self.seq.abs_tick();
            let _ = self.events.push(AudioEvent::Played(RawPlay { track, pitch, on, abs_tick }));
        }
    }

    fn apply(&mut self, ev: SeqEvent) {
        match ev {
            SeqEvent::On { track, pitch, velocity } => self.note_on(track, pitch, velocity),
            SeqEvent::Off { track, pitch } => self.note_off(track, pitch),
            SeqEvent::Click { accent } => self.click.trigger(accent),
        }
    }

    fn note_on(&mut self, track: TrackId, pitch: u8, velocity: f32) {
        match track {
            TrackId::Drums => self.drums.trigger(pitch, velocity),
            _ => self.synths[track.index()].note_on(pitch, velocity),
        }
    }

    /// Drums ignore note-off: each hit plays out on its own.
    fn note_off(&mut self, track: TrackId, pitch: u8) {
        if track != TrackId::Drums {
            self.synths[track.index()].note_off(pitch);
        }
    }

    fn mix_frame(&mut self, delay_len: usize) -> (f32, f32) {
        let drums = self.drums.render();
        let raw = [self.synths[0].render(), self.synths[1].render(), self.synths[2].render(), (drums, drums)];
        let (mut dry, mut reverb_send, mut delay_send, mut chorus_send) = ([0.0; 2], [0.0; 2], [0.0; 2], 0.0);
        for (i, &(l, r)) in raw.iter().enumerate() {
            // Muted tracks still render so their notes keep moving and don't resume frozen.
            if self.silenced[i] {
                continue;
            }
            let lv = &mut self.levels[i];
            let gain = volume_gain(lv.volume.next());
            let (pan_l, pan_r) = pan_gains(lv.pan.next());
            let mut side = [l, r];
            for (ch, x) in side.iter_mut().enumerate() {
                let y = self.inserts[i][ch].process(*x);
                *x = self.filters[i][ch].process(y, self.filter_modes[i], self.sample_rate) * gain;
            }
            let s = [side[0] * pan_l, side[1] * pan_r];
            let (reverb, delay, chorus) = (lv.reverb.next(), lv.delay.next(), lv.chorus.next());
            for ch in 0..2 {
                dry[ch] += s[ch];
                reverb_send[ch] += s[ch] * reverb;
                delay_send[ch] += s[ch] * delay;
            }
            chorus_send += 0.5 * (s[0] + s[1]) * chorus;
        }
        let click = self.click.render();
        let (cl, cr) = self.chorus.process(chorus_send);

        let (dl, dr) = self.delay.process(delay_send[0], delay_send[1], delay_len, self.fx.feedback);
        let reverb_in = [reverb_send[0] + dl * DELAY_INTO_REVERB, reverb_send[1] + dr * DELAY_INTO_REVERB];
        let mut wet = [0.0; 2];
        self.reverb.tick(&reverb_in, &mut wet);

        let master = self.fx.master;
        let mixed = [(dry[0] + click + dl + wet[0] + cl) * master, (dry[1] + click + dr + wet[1] + cr) * master];
        let mut limited = [0.0; 2];
        self.limiter.tick(&mixed, &mut limited);
        (limited[0].clamp(-1.0, 1.0), limited[1].clamp(-1.0, 1.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::protocol::{COMMAND_CAPACITY, EVENT_CAPACITY};
    use crate::audio::test_util::rms;
    use crate::project::{InsertType, LfoSync, LfoTrigger, LfoWave};
    use crate::project::Note;
    use std::time::Instant;
    use TrackId::{Bass, Chords, Drums, Lead};

    const SR: f32 = 48_000.0;

    struct Rig {
        e: Engine,
        tx: rtrb::Producer<AudioCommand>,
        rx: rtrb::Consumer<AudioEvent>,
        playhead: Arc<AtomicU64>,
    }

    fn rig() -> Rig {
        let (tx, commands) = rtrb::RingBuffer::new(COMMAND_CAPACITY);
        let (events, rx) = rtrb::RingBuffer::new(EVENT_CAPACITY);
        let playhead = Arc::new(AtomicU64::new(0));
        Rig { e: Engine::new(SR, commands, events, playhead.clone()), tx, rx, playhead }
    }

    impl Rig {
        fn send(&mut self, c: AudioCommand) {
            self.tx.push(c).unwrap();
        }
        fn render(&mut self, secs: f32, channels: usize) -> Vec<f32> {
            let frames = (secs * SR) as usize;
            let mut all = vec![0.0; frames * channels];
            for chunk in all.chunks_mut(128 * channels) {
                self.e.render(chunk, channels);
            }
            all
        }
        fn events(&mut self) -> Vec<AudioEvent> {
            std::iter::from_fn(|| self.rx.pop().ok()).collect()
        }
        fn played(&mut self) -> Vec<RawPlay> {
            self.events().into_iter().filter_map(|e| if let AudioEvent::Played(p) = e { Some(p) } else { None }).collect()
        }
    }

    fn peak(s: &[f32]) -> f32 {
        s.iter().fold(0.0f32, |m, x| m.max(x.abs()))
    }

    fn on(track: TrackId, pitch: u8) -> AudioCommand {
        AudioCommand::NoteOn { track, pitch, velocity: 1.0, key_time: None }
    }

    fn pattern(notes: &[Note]) -> Box<Pattern> {
        let mut p = Pattern::default();
        for &n in notes {
            p.insert(n);
        }
        Box::new(p)
    }

    #[test]
    fn silent_until_something_plays() {
        let mut r = rig();
        assert!(r.render(0.5, 2).iter().all(|x| *x == 0.0));
    }

    #[test]
    fn live_note_sounds_and_releases() {
        let mut r = rig();
        r.send(on(Chords, 60));
        assert!(peak(&r.render(0.5, 2)) > 0.01);
        r.send(AudioCommand::NoteOff { track: Chords, pitch: 60 });
        let s = r.render(3.0, 2);
        assert!(peak(&s[s.len() - 9_600..]) < 0.001);
    }

    #[test]
    fn sequenced_drums_play_after_play() {
        let mut r = rig();
        r.send(AudioCommand::SetPattern { track: Drums, pattern: pattern(&[Note { start: 0, len: 24, pitch: 0, velocity: 0.8 }]) });
        r.send(AudioCommand::Play { count_in: false });
        assert!(peak(&r.render(0.1, 2)) > 0.05);
    }

    #[test]
    fn recording_reports_played_notes() {
        let mut r = rig();
        r.send(AudioCommand::SetRecording(true));
        r.send(AudioCommand::Play { count_in: false });
        r.render(128.0 / SR, 2);
        r.send(on(Chords, 60));
        r.render(128.0 / SR, 2);
        let p = r.played();
        assert_eq!((p[0].track, p[0].pitch, p[0].on), (Chords, 60, true));
        assert!((0.0..2.0).contains(&p[0].abs_tick), "{}", p[0].abs_tick);
    }

    #[test]
    fn not_recording_reports_nothing() {
        let mut r = rig();
        r.send(AudioCommand::Play { count_in: false });
        r.send(on(Chords, 60));
        r.render(0.01, 2);
        assert!(r.played().is_empty());
    }

    #[test]
    fn replaced_pattern_comes_back_as_garbage() {
        let mut r = rig();
        r.send(AudioCommand::SetPattern { track: Bass, pattern: pattern(&[]) });
        r.send(AudioCommand::SetPattern { track: Bass, pattern: pattern(&[]) });
        r.render(0.01, 2);
        let garbage = r.events().into_iter().filter(|e| matches!(e, AudioEvent::Garbage(_))).count();
        assert_eq!(garbage, 2);
    }

    #[test]
    fn muted_track_is_silent() {
        let mut r = rig();
        let params = TrackParams { muted: true, ..TrackParams::default() };
        r.send(AudioCommand::SetTrackParams { track: Chords, params });
        r.send(on(Chords, 60));
        assert!(r.render(0.5, 2).iter().all(|x| *x == 0.0));
    }

    /// The biggest jump between neighbouring samples: a click shows up as one far above the rest.
    fn biggest_step(s: &[f32]) -> f32 {
        s.windows(2).fold(0.0f32, |m, w| m.max((w[1] - w[0]).abs()))
    }

    #[test]
    fn turning_pan_glides_instead_of_clicking() {
        use crate::audio::synth::index_of;
        let mut r = rig();
        r.send(AudioCommand::SetPreset { track: Lead, preset: index_of(Lead, "Soft Sine") });
        r.send(on(Lead, 48));
        let left = |s: &[f32]| s.chunks(2).map(|f| f[0]).collect::<Vec<f32>>();
        let before = left(&r.render(0.5, 2));
        r.send(AudioCommand::SetTrackParams { track: Lead, params: TrackParams { pan: 1.0, ..TrackParams::default() } });
        let after = left(&r.render(0.05, 2));
        let steady = biggest_step(&before[before.len() / 2..]);
        let across = [&before[before.len() - 100..], &after[..]].concat();
        assert!(biggest_step(&across) <= 2.0 * steady, "{} vs {steady}", biggest_step(&across));
    }

    #[test]
    fn output_never_exceeds_full_scale() {
        let mut r = rig();
        let mut loud = TrackParams {
            volume: 1.0,
            reverb: 1.0,
            delay: 1.0,
            chorus: 1.0,
            cutoff: 1.0,
            resonance: 1.0,
            sustain: 1.0,
            env_filter: 1.0,
            env_pitch: 1.0,
            lfo_pitch: 1.0,
            lfo_filter: 1.0,
            lfo_volume: 1.0,
            lfo_rate: 1.0,
            lfo_wave: LfoWave::SampleHold,
            insert: InsertType::Fuzz,
            insert_mix: 1.0,
            ..TrackParams::default()
        };
        loud.insert_knobs[InsertType::Fuzz.index()] = [1.0; 3];
        for track in TrackId::ALL {
            let notes: Vec<Note> = (0..32)
                .map(|step| {
                    let pitch = if track == Drums { (step % 8) as u8 } else { 36 + (step * 5 % 36) as u8 };
                    Note { start: step * 24, len: 24, pitch, velocity: 1.0 }
                })
                .collect();
            r.send(AudioCommand::SetPattern { track, pattern: pattern(&notes) });
            r.send(AudioCommand::SetTrackParams { track, params: loud });
        }
        r.send(AudioCommand::SetGlobalFx(GlobalFx { feedback: 0.9, master: 1.0, ..GlobalFx::default() }));
        for pitch in [48, 52, 55, 59, 62, 65, 69, 72] {
            r.send(on(Chords, pitch));
        }
        r.send(on(Lead, 72));
        r.send(AudioCommand::Play { count_in: false });
        let s = r.render(5.0, 2);
        assert!(s.iter().all(|x| x.is_finite()));
        assert!(peak(&s) <= 1.0);
        assert!(peak(&s) > 0.1);
    }

    #[test]
    fn latency_sample_is_reported() {
        let mut r = rig();
        r.send(AudioCommand::NoteOn { track: Chords, pitch: 60, velocity: 0.8, key_time: Some(Instant::now()) });
        r.render(0.01, 2);
        let found = r.events().into_iter().any(|e| matches!(e, AudioEvent::LatencySample { queue_ms } if queue_ms >= 0.0));
        assert!(found);
    }

    #[test]
    fn playhead_advances() {
        let mut r = rig();
        r.send(AudioCommand::SetTempo(120.0));
        r.send(AudioCommand::Play { count_in: false });
        r.render(1.0, 2);
        let tick = f64::from_bits(r.playhead.load(Ordering::Relaxed));
        assert!((tick - 192.0).abs() < 1.0, "{tick}");
    }

    #[test]
    fn extra_channels_are_zero() {
        let mut r = rig();
        r.send(on(Bass, 36));
        let s = r.render(0.2, 4);
        let channel = |c: usize| s.iter().skip(c).step_by(4).copied().collect::<Vec<_>>();
        assert!(peak(&channel(0)) > 0.0 && peak(&channel(1)) > 0.0);
        assert!(channel(2).iter().chain(channel(3).iter()).all(|x| *x == 0.0));
    }

    #[test]
    fn stop_releases_sequenced_notes() {
        let mut r = rig();
        r.send(AudioCommand::SetPattern { track: Chords, pattern: pattern(&[Note { start: 0, len: 768, pitch: 60, velocity: 1.0 }]) });
        r.send(AudioCommand::Play { count_in: false });
        r.render(0.4, 2);
        r.send(AudioCommand::Stop);
        let s = r.render(3.0, 2);
        assert!(peak(&s[s.len() - 9_600..]) < 0.001);
    }

    fn left(s: &[f32]) -> Vec<f32> {
        s.iter().step_by(2).copied().collect()
    }

    fn window(s: &[f32], from: f32, to: f32) -> &[f32] {
        &s[(from * SR) as usize..(to * SR) as usize]
    }

    /// Holds `pitch` on `track` with `params`, and renders `secs` of stereo.
    fn hold(track: TrackId, pitch: u8, params: TrackParams, secs: f32) -> Vec<f32> {
        let mut r = rig();
        r.send(AudioCommand::SetTrackParams { track, params });
        r.send(on(track, pitch));
        r.render(secs, 2)
    }

    /// Like `hold`, on the Lead track playing Square Lead: a mono sound, centred.
    fn hold_mono_lead(pitch: u8, params: TrackParams, secs: f32) -> Vec<f32> {
        let mut r = rig();
        let preset = crate::audio::synth::index_of(Lead, "Square Lead");
        r.send(AudioCommand::SetPreset { track: Lead, preset });
        r.send(AudioCommand::SetTrackParams { track: Lead, params });
        r.send(on(Lead, pitch));
        r.render(secs, 2)
    }

    fn with_insert(kind: InsertType, knobs: [f32; 3]) -> TrackParams {
        let mut p = TrackParams { insert: kind, ..TrackParams::default() };
        p.insert_knobs[kind.index()] = knobs;
        p
    }

    fn differ(a: &[f32], b: &[f32]) -> f32 {
        let d: Vec<f32> = a.iter().zip(b).map(|(x, y)| x - y).collect();
        rms(&d)
    }

    #[test]
    fn chorus_send_adds_stereo_width() {
        let dry = hold_mono_lead(60, TrackParams::default(), 0.3);
        assert!(dry.chunks(2).all(|f| f[0] == f[1]));
        let wide = hold_mono_lead(60, TrackParams { chorus: 1.0, ..TrackParams::default() }, 0.3);
        assert!(wide.chunks(2).any(|f| (f[0] - f[1]).abs() > 1e-3));
    }

    #[test]
    fn insert_changes_the_track() {
        let off = hold(Bass, 36, TrackParams::default(), 0.3);
        let fuzz = hold(Bass, 36, with_insert(InsertType::Fuzz, [1.0, 0.5, 0.5]), 0.3);
        assert!(differ(&off, &fuzz) > 0.01);
    }

    #[test]
    fn drums_get_the_insert() {
        let off = hold(Drums, 0, TrackParams::default(), 0.3);
        let crushed = hold(Drums, 0, with_insert(InsertType::Crush, [1.0; 3]), 0.3);
        assert!(differ(&off, &crushed) > 0.01);
    }

    #[test]
    fn volume_drop_fades_out() {
        let mut r = rig();
        let params = TrackParams { volume: 1.0, ..TrackParams::default() };
        r.send(AudioCommand::SetTrackParams { track: Lead, params });
        r.send(on(Lead, 60));
        let before = rms(&left(&r.render(0.3, 2))[(0.29 * SR) as usize..]);
        r.send(AudioCommand::SetTrackParams { track: Lead, params: TrackParams { volume: 0.0, ..params } });
        let after = left(&r.render(0.06, 2));
        // Measured after the limiter's 1 ms look-ahead, which still holds the sound from before.
        assert!(rms(window(&after, 0.002, 0.004)) > 0.1 * before, "no instant drop");
        assert!(rms(window(&after, 0.05, 0.06)) < 1e-4, "but silent soon after");
    }

    #[test]
    fn synced_lfo_follows_the_playhead() {
        let chopper = TrackParams {
            lfo_wave: LfoWave::Square,
            lfo_volume: 1.0,
            lfo_sync: LfoSync::Quarter,
            lfo_trigger: LfoTrigger::Free,
            ..TrackParams::default()
        };
        // At 100 bpm a quarter note is 0.6 s: loud for 0.3 s from Play, then silent for 0.3 s,
        // however long the LFO was already running before Play.
        for count_in in [false, true] {
            let mut r = rig();
            r.send(AudioCommand::SetTempo(100.0));
            r.send(AudioCommand::SetTrackParams { track: Lead, params: chopper });
            r.render(0.1, 2);
            r.send(AudioCommand::Play { count_in });
            r.send(on(Lead, 60));
            let s = left(&r.render(0.55, 2));
            assert!(rms(window(&s, 0.05, 0.25)) > 0.01, "count-in {count_in}");
            assert!(rms(window(&s, 0.35, 0.55)) < 1e-4, "count-in {count_in}");
        }
    }

    #[test]
    #[cfg_attr(debug_assertions, ignore = "timing needs a release build")]
    fn renders_faster_than_real_time() {
        let mut r = rig();
        let inserts = [InsertType::Chorus, InsertType::Flanger, InsertType::Fuzz, InsertType::Crush];
        for (track, kind) in TrackId::ALL.into_iter().zip(inserts) {
            let params = TrackParams {
                reverb: 0.5,
                delay: 0.5,
                chorus: 0.5,
                env_filter: 0.5,
                env_pitch: 0.5,
                lfo_pitch: 0.5,
                lfo_filter: 0.5,
                lfo_volume: 0.5,
                insert: kind,
                ..TrackParams::default()
            };
            r.send(AudioCommand::SetTrackParams { track, params });
        }
        // The heaviest sounds: seven-copy supersaws on Chords and Lead, a unison Reese on Bass.
        use crate::audio::synth::index_of;
        for (track, sound) in [(Chords, "Supersaw Pad"), (Lead, "Supersaw Lead"), (Bass, "Reese Bass")] {
            r.send(AudioCommand::SetPreset { track, preset: index_of(track, sound) });
        }
        let beat: Vec<Note> = (0..16).map(|step| Note { start: step * 24, len: 24, pitch: (step % 8) as u8, velocity: 1.0 }).collect();
        r.send(AudioCommand::SetPattern { track: Drums, pattern: pattern(&beat) });
        for pitch in [48, 52, 55, 59, 62, 65, 69, 72] {
            r.send(on(Chords, pitch));
        }
        r.send(on(Lead, 72));
        r.send(on(Bass, 36));
        r.send(AudioCommand::Play { count_in: false });
        let start = Instant::now();
        r.render(1.0, 2);
        let took = start.elapsed().as_secs_f32();
        assert!(took < 0.25, "1 s of audio took {took:.3} s");
    }

    #[test]
    fn soloing_a_track_silences_the_others() {
        let mut r = rig();
        r.send(AudioCommand::SetTrackParams { track: Bass, params: TrackParams { solo: true, ..TrackParams::default() } });
        r.send(on(Chords, 60));
        assert!(r.render(0.5, 2).iter().all(|x| *x == 0.0));
        r.send(on(Bass, 36));
        assert!(r.render(0.5, 2).iter().any(|x| *x != 0.0));
    }

    #[test]
    fn pan_hard_left_silences_the_right_side() {
        let s = hold(Lead, 60, TrackParams { pan: -1.0, ..TrackParams::default() }, 0.3);
        // Pan glides there from the centre, like volume, over the first moments.
        let s = &s[2 * (0.1 * SR) as usize..];
        assert!(s.chunks(2).all(|f| f[1].abs() < 1e-6));
        assert!(s.chunks(2).any(|f| f[0].abs() > 0.01));
    }

    #[test]
    fn drums_follow_pan() {
        let s = hold(Drums, 0, TrackParams { pan: 1.0, ..TrackParams::default() }, 0.3);
        let s = &s[2 * (0.1 * SR) as usize..];
        assert!(s.chunks(2).all(|f| f[0].abs() < 1e-6));
        assert!(s.chunks(2).any(|f| f[1].abs() > 0.01));
    }

    #[test]
    fn a_stereo_insert_keeps_a_centred_mono_track_centred() {
        let s = hold_mono_lead(60, with_insert(InsertType::Phaser, [0.6, 0.8, 0.5]), 0.3);
        assert!(s.chunks(2).all(|f| f[0] == f[1]));
    }
}
