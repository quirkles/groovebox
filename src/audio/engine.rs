//! Everything the audio thread owns, and the render loop the audio callback runs.
//!
//! `Engine::new` allocates all of it up front; `render` never allocates, frees or locks.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use fundsp::prelude32::{AudioUnit, limiter_stereo, reverb_stereo};

use super::drums::DrumTrack;
use super::dsp::delay::{StereoDelay, delay_samples};
use super::dsp::filter::TrackFilter;
use super::metronome::Metronome;
use super::params::{FilterMode, filter_mode, volume_gain};
use super::protocol::{AudioCommand, AudioEvent};
use super::sequencer::{Scheduled, SeqEvent, Sequencer};
use super::synth::SynthTrack;
use crate::project::{GlobalFx, Pattern, TrackId, TrackParams};
use crate::record::RawPlay;

/// The limiter looks this far ahead, which delays everything by the same amount.
pub const LIMITER_LOOKAHEAD_S: f32 = 0.001;

/// How much of the delay's output also goes into the reverb.
const DELAY_INTO_REVERB: f32 = 0.3;

pub struct Engine {
    sample_rate: f32,
    commands: rtrb::Consumer<AudioCommand>,
    events: rtrb::Producer<AudioEvent>,
    playhead: Arc<AtomicU64>,
    seq: Sequencer,
    patterns: [Box<Pattern>; 4],
    params: [TrackParams; 4],
    filter_modes: [FilterMode; 4],
    synths: [SynthTrack; 3],
    drums: DrumTrack,
    click: Metronome,
    filters: [TrackFilter; 4],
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
            filter_modes: params.map(|p| filter_mode(p.filter)),
            synths: [TrackId::Chords, TrackId::Lead, TrackId::Bass].map(|t| SynthTrack::new(t, sample_rate)),
            drums: DrumTrack::new(sample_rate),
            click: Metronome::new(sample_rate),
            filters: [TrackFilter::default(); 4],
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
        self.scratch.clear();
        let muted = self.params.map(|p| p.muted);
        self.seq.advance(frames, &self.patterns, muted, self.metronome, &mut self.scratch);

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
                }
                AudioCommand::SetSwing(swing) => self.seq.set_swing(swing),
                AudioCommand::SetTrackParams { track, params } => {
                    let i = track.index();
                    self.params[i] = params;
                    self.filter_modes[i] = filter_mode(params.filter);
                    match track {
                        TrackId::Drums => self.drums.set_shape(params.tune, params.decay),
                        _ => self.synths[i].set_shape(params.attack, params.release),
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
        let raw = [self.synths[0].render(), self.synths[1].render(), self.synths[2].render(), self.drums.render()];
        let (mut dry, mut reverb_send, mut delay_send) = (0.0, 0.0, 0.0);
        for (i, &x) in raw.iter().enumerate() {
            let p = &self.params[i];
            // Muted tracks still render so their notes keep moving and don't resume frozen.
            if p.muted {
                continue;
            }
            let s = self.filters[i].process(x, self.filter_modes[i], self.sample_rate) * volume_gain(p.volume);
            dry += s;
            reverb_send += s * p.reverb;
            delay_send += s * p.delay;
        }
        dry += self.click.render();

        let (dl, dr) = self.delay.process(delay_send, delay_send, delay_len, self.fx.feedback);
        let reverb_in = [reverb_send + dl * DELAY_INTO_REVERB, reverb_send + dr * DELAY_INTO_REVERB];
        let mut wet = [0.0; 2];
        self.reverb.tick(&reverb_in, &mut wet);

        let master = self.fx.master;
        let mixed = [(dry + dl + wet[0]) * master, (dry + dr + wet[1]) * master];
        let mut limited = [0.0; 2];
        self.limiter.tick(&mixed, &mut limited);
        (limited[0].clamp(-1.0, 1.0), limited[1].clamp(-1.0, 1.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::protocol::{COMMAND_CAPACITY, EVENT_CAPACITY};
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

    #[test]
    fn output_never_exceeds_full_scale() {
        let mut r = rig();
        let loud = TrackParams { volume: 1.0, reverb: 1.0, delay: 1.0, ..TrackParams::default() };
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
}
