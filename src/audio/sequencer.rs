//! The transport and note scheduler. Runs on the audio thread: no allocation.

use crate::music::timing::{TICKS_PER_BAR, TICKS_PER_QUARTER, samples_per_tick, swing_tick};
use crate::project::{Pattern, TrackId};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SeqEvent {
    On { track: TrackId, pitch: u8, velocity: f32 },
    Off { track: TrackId, pitch: u8 },
    Click { accent: bool },
}

/// (frame offset within the block, event)
pub type Scheduled = (usize, SeqEvent);

#[derive(Clone, Copy)]
struct Active {
    track: TrackId,
    pitch: u8,
    off_tick: f64,
}

pub struct Sequencer {
    sample_rate: f32,
    bpm: f32,
    swing: f32,
    loop_ticks: u32,
    playing: bool,
    abs_tick: f64,
    active: [Option<Active>; Sequencer::MAX_ACTIVE],
}

impl Sequencer {
    pub const MAX_ACTIVE: usize = 128;

    pub fn new(sample_rate: f32) -> Self {
        Sequencer {
            sample_rate,
            bpm: 120.0,
            swing: 0.0,
            loop_ticks: 2 * TICKS_PER_BAR,
            playing: false,
            abs_tick: 0.0,
            active: [None; Self::MAX_ACTIVE],
        }
    }

    pub fn set_tempo(&mut self, bpm: f32) {
        self.bpm = bpm.clamp(20.0, 400.0);
    }

    pub fn set_swing(&mut self, swing: f32) {
        self.swing = swing;
    }

    pub fn set_loop_ticks(&mut self, ticks: u32) {
        self.loop_ticks = ticks.max(TICKS_PER_QUARTER);
    }

    /// Starts from beat 1, or a bar before it with the count-in.
    pub fn play(&mut self, count_in: bool) {
        self.playing = true;
        self.abs_tick = if count_in { -(TICKS_PER_BAR as f64) } else { 0.0 };
    }

    /// Stops and releases every note the sequencer started.
    pub fn stop(&mut self, out: &mut Vec<Scheduled>) {
        for slot in &mut self.active {
            if let Some(a) = slot.take() {
                push(out, (0, SeqEvent::Off { track: a.track, pitch: a.pitch }));
            }
        }
        self.playing = false;
        self.abs_tick = 0.0;
    }

    pub fn is_playing(&self) -> bool {
        self.playing
    }

    pub fn abs_tick(&self) -> f64 {
        self.abs_tick
    }

    /// Moves time on by `frames` and adds everything due in that span to `out`.
    pub fn advance(
        &mut self,
        frames: usize,
        patterns: &[Box<Pattern>; 4],
        muted: [bool; 4],
        metronome: bool,
        out: &mut Vec<Scheduled>,
    ) {
        if !self.playing || frames == 0 {
            return;
        }
        let spt = samples_per_tick(self.sample_rate, self.bpm);
        let t0 = self.abs_tick;
        let t1 = t0 + frames as f64 / spt;
        // An event belongs to the block whose frame it rounds into, so nothing falls between blocks.
        let frame_of = |tick: f64| -> Option<usize> {
            let f = ((tick - t0) * spt + 0.5).floor();
            (f >= 0.0 && f < frames as f64).then_some(f as usize)
        };

        // Clicks on every beat: always during the count-in, otherwise when the metronome is on.
        let beat = TICKS_PER_QUARTER as f64;
        let mut k = ((t0 - 1.0) / beat).floor() as i64;
        while (k as f64) * beat < t1 + 1.0 {
            let tick = k as f64 * beat;
            if let Some(f) = frame_of(tick)
                && (tick < 0.0 || metronome)
            {
                let accent = k.rem_euclid((TICKS_PER_BAR / TICKS_PER_QUARTER) as i64) == 0;
                push(out, (f, SeqEvent::Click { accent }));
            }
            k += 1;
        }

        // Notes, once past the count-in.
        if t1 > 0.0 {
            let loop_ticks = self.loop_ticks as f64;
            let first = ((t0.max(0.0) - 1.0) / loop_ticks).floor().max(0.0) as i64;
            let last = ((t1 + 1.0) / loop_ticks).floor() as i64;
            for cycle in first..=last {
                let base = cycle as f64 * loop_ticks;
                for (track, pattern) in TrackId::ALL.into_iter().zip(patterns.iter()) {
                    if muted[track.index()] {
                        continue;
                    }
                    for note in pattern.notes() {
                        if note.start >= self.loop_ticks {
                            continue;
                        }
                        let tick = base + swing_tick(note.start as f64, self.swing);
                        // The end is swung too, so a swung note keeps its length.
                        let off_tick = base + swing_tick((note.start + note.len) as f64, self.swing);
                        let Some(f) = frame_of(tick) else { continue };
                        let pitch = note.pitch;
                        // A note already sounding on this pitch ends here, so the two can't cut each other off later.
                        let sounding = self.active.iter().position(|s| matches!(s, Some(a) if a.track == track && a.pitch == pitch));
                        let slot = match sounding {
                            Some(i) => {
                                let own_off = self.active[i].and_then(|a| frame_of(a.off_tick));
                                push(out, (own_off.filter(|&o| o < f).unwrap_or(f), SeqEvent::Off { track, pitch }));
                                Some(i)
                            }
                            None => self.active.iter().position(|s| s.is_none()),
                        };
                        let Some(i) = slot else { continue };
                        self.active[i] = Some(Active { track, pitch, off_tick });
                        push(out, (f, SeqEvent::On { track, pitch, velocity: note.velocity }));
                    }
                }
            }
        }

        // Note offs due in this block, including ones for notes that started in it.
        for slot in &mut self.active {
            if let Some(a) = *slot {
                let due = frame_of(a.off_tick).or_else(|| (a.off_tick < t0).then_some(0));
                if let Some(f) = due {
                    push(out, (f, SeqEvent::Off { track: a.track, pitch: a.pitch }));
                    *slot = None;
                }
            }
        }

        out.sort_unstable_by_key(|&(f, e)| (f, order(e)));
        self.abs_tick = t1;
    }
}

/// At the same frame: offs first (so a repeated note retriggers), then clicks, then ons.
fn order(e: SeqEvent) -> u8 {
    match e {
        SeqEvent::Off { .. } => 0,
        SeqEvent::Click { .. } => 1,
        SeqEvent::On { .. } => 2,
    }
}

/// Pushes without ever growing the vec (growing would allocate on the audio thread).
fn push(out: &mut Vec<Scheduled>, item: Scheduled) {
    if out.len() < out.capacity() {
        out.push(item);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::Note;
    use TrackId::Chords;

    const SR: f32 = 48_000.0;

    fn pats(notes: &[Note]) -> [Box<Pattern>; 4] {
        let mut chords = Pattern::default();
        for &n in notes {
            chords.insert(n);
        }
        [Box::new(chords), Box::default(), Box::default(), Box::default()]
    }

    fn note(start: u32, len: u32, pitch: u8) -> Note {
        Note { start, len, pitch, velocity: 0.8 }
    }

    struct Run {
        seq: Sequencer,
        frame: u64,
        events: Vec<(u64, SeqEvent)>,
    }

    impl Run {
        fn new(loop_ticks: u32) -> Self {
            let mut seq = Sequencer::new(SR);
            seq.set_loop_ticks(loop_ticks);
            Run { seq, frame: 0, events: vec![] }
        }
        fn go(&mut self, p: &[Box<Pattern>; 4], frames: usize, block: usize, muted: [bool; 4], metro: bool) {
            let mut out = Vec::with_capacity(512);
            let end = self.frame + frames as u64;
            while self.frame < end {
                let n = block.min((end - self.frame) as usize);
                out.clear();
                self.seq.advance(n, p, muted, metro, &mut out);
                self.events.extend(out.iter().map(|&(o, e)| (self.frame + o as u64, e)));
                self.frame += n as u64;
            }
        }
        fn run(&mut self, p: &[Box<Pattern>; 4], frames: usize) {
            self.go(p, frames, 128, [false; 4], false);
        }
        fn ons(&self) -> Vec<(u64, u8)> {
            self.events.iter().filter_map(|&(f, e)| matches!(e, SeqEvent::On { .. }).then(|| (f, pitch(e)))).collect()
        }
        fn offs(&self) -> Vec<u64> {
            self.events.iter().filter(|(_, e)| matches!(e, SeqEvent::Off { .. })).map(|&(f, _)| f).collect()
        }
        fn clicks(&self) -> Vec<(u64, bool)> {
            self.events
                .iter()
                .filter_map(|&(f, e)| if let SeqEvent::Click { accent } = e { Some((f, accent)) } else { None })
                .collect()
        }
    }

    fn pitch(e: SeqEvent) -> u8 {
        match e {
            SeqEvent::On { pitch, .. } | SeqEvent::Off { pitch, .. } => pitch,
            SeqEvent::Click { .. } => 0,
        }
    }

    #[test]
    fn plays_note_at_exact_frame() {
        let p = pats(&[note(96, 24, 60)]);
        let mut r = Run::new(384);
        r.seq.play(false);
        r.run(&p, 50_000);
        assert_eq!(r.ons()[0].0, 24_000);
    }

    #[test]
    fn note_off_after_length() {
        let p = pats(&[note(96, 24, 60)]);
        let mut r = Run::new(384);
        r.seq.play(false);
        r.run(&p, 50_000);
        assert_eq!(r.offs()[0], 30_000);
    }

    #[test]
    fn loop_repeats() {
        let p = pats(&[note(0, 24, 60)]);
        let mut r = Run::new(384);
        r.seq.play(false);
        r.run(&p, 288_000);
        assert_eq!(r.ons().iter().map(|o| o.0).collect::<Vec<_>>(), [0, 96_000, 192_000]);
    }

    #[test]
    fn count_in_clicks_then_plays() {
        let p = pats(&[note(0, 24, 60)]);
        let mut r = Run::new(384);
        r.seq.play(true);
        r.run(&p, 100_000);
        let clicks = r.clicks();
        assert_eq!(clicks.iter().map(|c| c.0).collect::<Vec<_>>(), [0, 24_000, 48_000, 72_000]);
        assert_eq!(clicks.iter().map(|c| c.1).collect::<Vec<_>>(), [true, false, false, false]);
        assert_eq!(r.ons()[0].0, 96_000);
    }

    #[test]
    fn metronome_clicks_every_beat() {
        let p = pats(&[]);
        let mut r = Run::new(384);
        r.seq.play(false);
        r.go(&p, 96_000, 128, [false; 4], true);
        assert_eq!(r.clicks().iter().map(|c| c.1).collect::<Vec<_>>(), [true, false, false, false]);
    }

    #[test]
    fn swing_delays_offbeat_sixteenths() {
        let p = pats(&[note(24, 12, 60)]);
        let mut r = Run::new(384);
        r.seq.set_swing(1.0);
        r.seq.play(false);
        r.run(&p, 20_000);
        assert_eq!(r.ons()[0].0, 9_000);
    }

    #[test]
    fn muted_track_schedules_nothing() {
        let p = pats(&[note(0, 24, 60)]);
        let mut r = Run::new(384);
        r.seq.play(false);
        r.go(&p, 96_000, 128, [true, false, false, false], false);
        assert!(r.ons().is_empty());
    }

    #[test]
    fn tempo_change_mid_play_fires_each_note_once() {
        let p = pats(&[note(0, 24, 60), note(96, 24, 61), note(192, 24, 62), note(288, 24, 63)]);
        let mut r = Run::new(384);
        r.seq.play(false);
        r.run(&p, 96_000);
        r.seq.set_tempo(90.0);
        r.run(&p, 256_000);
        for pitch in 60..=63 {
            assert_eq!(r.ons().iter().filter(|o| o.1 == pitch).count(), 3, "pitch {pitch}");
        }
    }

    #[test]
    fn notes_beyond_loop_end_never_fire() {
        let p = pats(&[note(500, 24, 60)]);
        let mut r = Run::new(384);
        r.seq.play(false);
        r.run(&p, 288_000);
        assert!(r.ons().is_empty());
    }

    #[test]
    fn stop_releases_active_notes() {
        let p = pats(&[note(0, 384, 60)]);
        let mut r = Run::new(384);
        r.seq.play(false);
        r.run(&p, 1_000);
        let mut out = Vec::with_capacity(512);
        r.seq.stop(&mut out);
        assert!(out.contains(&(0, SeqEvent::Off { track: Chords, pitch: 60 })));
        assert!(!r.seq.is_playing());
    }

    #[test]
    fn offs_come_before_ons_at_the_same_frame() {
        let p = pats(&[note(0, 24, 60), note(24, 24, 60)]);
        let mut r = Run::new(384);
        r.seq.play(false);
        r.run(&p, 10_000);
        let at_6000: Vec<_> = r.events.iter().filter(|e| e.0 == 6_000).map(|e| e.1).collect();
        assert!(matches!(at_6000[..], [SeqEvent::Off { .. }, SeqEvent::On { .. }]), "{at_6000:?}");
    }

    #[test]
    fn block_offsets_are_exact() {
        let p = pats(&[note(96, 24, 60)]);
        let mut seq = Sequencer::new(SR);
        seq.set_loop_ticks(384);
        seq.play(false);
        let mut out = Vec::with_capacity(512);
        let mut start = 0;
        loop {
            out.clear();
            seq.advance(128, &p, [false; 4], false, &mut out);
            if let Some(&(offset, _)) = out.iter().find(|(_, e)| matches!(e, SeqEvent::On { .. })) {
                assert_eq!((start, offset), (23_936, 64));
                break;
            }
            start += 128;
            assert!(start < 30_000);
        }
    }

    #[test]
    fn stopped_sequencer_does_nothing() {
        let p = pats(&[note(0, 24, 60)]);
        let mut r = Run::new(384);
        r.run(&p, 10_000);
        assert!(r.events.is_empty());
        assert_eq!(r.seq.abs_tick(), 0.0);
    }

    #[test]
    fn swung_notes_keep_their_length() {
        let p = pats(&[note(24, 24, 60), note(48, 24, 60)]);
        let mut r = Run::new(384);
        r.seq.set_swing(1.0);
        r.seq.play(false);
        r.run(&p, 30_000);
        assert_eq!(r.ons().iter().map(|o| o.0).collect::<Vec<_>>(), [9_000, 12_000]);
        assert_eq!(r.offs(), [12_000, 21_000]);
    }

    #[test]
    fn repeated_pitch_releases_previous_first() {
        let p = pats(&[note(0, 72, 60), note(24, 24, 60)]);
        let mut r = Run::new(384);
        r.seq.play(false);
        r.run(&p, 30_000);
        assert_eq!(r.offs(), [6_000, 12_000]);
        let at_6000: Vec<_> = r.events.iter().filter(|e| e.0 == 6_000).map(|e| e.1).collect();
        assert!(matches!(at_6000[..], [SeqEvent::Off { .. }, SeqEvent::On { .. }]), "{at_6000:?}");
    }
}
