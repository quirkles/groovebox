//! Turns notes played live (as the audio thread heard them) into pattern notes.

use crate::music::timing::{TICKS_PER_STEP, quantize_tick, unswing_tick};
use crate::project::{History, NORMAL_VELOCITY, Note, Project, TrackId};

/// One key going down or up while recording, stamped by the audio thread.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RawPlay {
    pub track: TrackId,
    pub pitch: u8,
    pub on: bool,
    /// Ticks since play started; negative during the count-in.
    pub abs_tick: f64,
}

#[derive(Clone, Copy, Debug)]
pub struct RecordCtx {
    pub loop_ticks: u32,
    pub quantize: bool,
    pub swing: f32,
}

impl RecordCtx {
    pub fn from_project(p: &Project) -> Self {
        RecordCtx { loop_ticks: p.loop_ticks(), quantize: p.quantize, swing: p.swing }
    }
}

#[derive(Default)]
pub struct Recorder {
    /// Notes whose key is still down: (track, pitch, abs tick of the note on).
    open: Vec<(TrackId, u8, f64)>,
    /// The loop cycle that last got an undo checkpoint.
    checkpoint_cycle: Option<i64>,
}

impl Recorder {
    /// A key hit this close before beat 1 still counts, as beat 1 (quantize on only).
    pub const EARLY_GRACE_TICKS: f64 = 12.0;

    pub fn begin_session(&mut self) {
        self.open.clear();
        self.checkpoint_cycle = None;
    }

    pub fn reset_checkpoint(&mut self) {
        self.checkpoint_cycle = None;
    }

    pub fn handle(&mut self, ev: RawPlay, ctx: &RecordCtx, project: &mut Project, history: &mut History) {
        let held = self.open.iter().position(|&(t, p, _)| t == ev.track && p == ev.pitch);
        if ev.on {
            let tick = if ev.abs_tick >= 0.0 {
                ev.abs_tick
            } else if ctx.quantize && ev.abs_tick >= -Self::EARLY_GRACE_TICKS {
                0.0
            } else {
                return; // count-in
            };
            if let Some(i) = held {
                let (track, pitch, on) = self.open.remove(i);
                self.commit(track, pitch, on, tick, ctx, project, history);
            }
            self.open.push((ev.track, ev.pitch, tick));
        } else if let Some(i) = held {
            let (track, pitch, on) = self.open.remove(i);
            self.commit(track, pitch, on, ev.abs_tick, ctx, project, history);
        }
    }

    pub fn flush(&mut self, abs_tick: f64, ctx: &RecordCtx, project: &mut Project, history: &mut History) {
        for (track, pitch, on) in std::mem::take(&mut self.open) {
            self.commit(track, pitch, on, abs_tick, ctx, project, history);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn commit(
        &mut self,
        track: TrackId,
        pitch: u8,
        on: f64,
        off: f64,
        ctx: &RecordCtx,
        project: &mut Project,
        history: &mut History,
    ) {
        let loop_ticks = ctx.loop_ticks as f64;
        let mut cycle = (on / loop_ticks).floor() as i64;
        let straight = unswing_tick(on - cycle as f64 * loop_ticks, ctx.swing);
        let mut start = if ctx.quantize { quantize_tick(straight) } else { straight.round().max(0.0) as u32 };
        if start >= ctx.loop_ticks {
            start = 0; // landed on the next cycle's beat 1
            cycle += 1;
        }
        let held = (off - on).max(0.0);
        let len = if ctx.quantize { quantize_tick(held).max(TICKS_PER_STEP) } else { (held.round() as u32).max(1) };
        let len = len.min(ctx.loop_ticks - start);
        if self.checkpoint_cycle != Some(cycle) {
            history.checkpoint(&project.note_state());
            self.checkpoint_cycle = Some(cycle);
        }
        project.track_mut(track).pattern.insert(Note { start, len, pitch, velocity: NORMAL_VELOCITY });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::Note;
    use TrackId::{Bass, Chords};

    struct Rig {
        rec: Recorder,
        project: Project,
        history: History,
        ctx: RecordCtx,
    }

    fn rig(quantize: bool, swing: f32) -> Rig {
        let mut project = Project::default();
        for id in TrackId::ALL {
            project.track_mut(id).pattern.clear();
        }
        project.loop_bars = crate::project::LoopBars::One;
        Rig {
            rec: Recorder::default(),
            project,
            history: History::default(),
            ctx: RecordCtx { loop_ticks: 384, quantize, swing },
        }
    }

    impl Rig {
        fn send(&mut self, track: TrackId, pitch: u8, on: bool, abs_tick: f64) {
            let ev = RawPlay { track, pitch, on, abs_tick };
            self.rec.handle(ev, &self.ctx, &mut self.project, &mut self.history);
        }
        fn play(&mut self, track: TrackId, pitch: u8, on: f64, off: f64) {
            self.send(track, pitch, true, on);
            self.send(track, pitch, false, off);
        }
        fn flush(&mut self, abs_tick: f64) {
            self.rec.flush(abs_tick, &self.ctx, &mut self.project, &mut self.history);
        }
        fn notes(&self, track: TrackId) -> Vec<Note> {
            self.project.track(track).pattern.notes().to_vec()
        }
        fn first(&self, track: TrackId) -> (u32, u32) {
            let n = self.notes(track)[0];
            (n.start, n.len)
        }
    }

    #[test]
    fn quantized_note_lands_on_nearest_step() {
        let mut r = rig(true, 0.0);
        r.play(Chords, 60, 50.0, 70.0);
        assert_eq!(r.notes(Chords), [Note { start: 48, len: 24, pitch: 60, velocity: 0.8 }]);
    }

    #[test]
    fn later_cycles_wrap_into_the_loop() {
        let mut r = rig(true, 0.0);
        r.play(Chords, 60, 483.0, 500.0);
        assert_eq!(r.first(Chords).0, 96);
    }

    #[test]
    fn slightly_early_first_note_lands_on_beat_one() {
        let mut r = rig(true, 0.0);
        r.play(Chords, 60, -5.0, 20.0);
        assert_eq!(r.first(Chords).0, 0);
    }

    #[test]
    fn notes_during_count_in_are_ignored() {
        let mut r = rig(true, 0.0);
        r.play(Chords, 60, -100.0, -80.0);
        assert!(r.notes(Chords).is_empty());
    }

    #[test]
    fn note_held_past_loop_end_is_clamped() {
        let mut r = rig(true, 0.0);
        r.play(Chords, 60, 360.0, 500.0);
        assert_eq!(r.first(Chords), (360, 24));
    }

    #[test]
    fn late_note_near_loop_end_wraps_to_beat_one() {
        let mut r = rig(true, 0.0);
        r.play(Chords, 60, 380.0, 390.0);
        assert_eq!(r.first(Chords).0, 0);
    }

    #[test]
    fn unquantized_keeps_exact_timing() {
        let mut r = rig(false, 0.0);
        r.play(Chords, 60, 50.0, 61.0);
        assert_eq!(r.first(Chords), (50, 11));
    }

    #[test]
    fn unquantized_removes_swing() {
        let mut r = rig(false, 1.0);
        r.play(Chords, 60, 36.0, 40.0);
        assert_eq!(r.first(Chords).0, 24);
    }

    #[test]
    fn quantize_follows_swung_grid() {
        let mut r = rig(true, 1.0);
        r.play(Chords, 60, 35.0, 40.0);
        assert_eq!(r.first(Chords).0, 24);
    }

    #[test]
    fn one_undo_step_per_cycle() {
        let mut r = rig(true, 0.0);
        r.play(Chords, 60, 0.0, 10.0);
        r.play(Chords, 62, 100.0, 110.0);
        r.play(Chords, 64, 400.0, 410.0);
        assert_eq!(r.history.undo_len(), 2);
    }

    #[test]
    fn checkpoint_is_taken_before_the_first_note() {
        let mut r = rig(true, 0.0);
        r.play(Chords, 60, 0.0, 10.0);
        let before = r.history.undo(&r.project.note_state()).unwrap();
        assert!(before.patterns[0].notes().is_empty());
    }

    #[test]
    fn flush_closes_held_notes() {
        let mut r = rig(true, 0.0);
        r.send(Chords, 60, true, 96.0);
        r.flush(150.0);
        assert_eq!(r.first(Chords), (96, 48));
    }

    #[test]
    fn off_without_on_is_ignored() {
        let mut r = rig(true, 0.0);
        r.send(Chords, 60, false, 10.0);
        assert!(r.notes(Chords).is_empty());
        assert_eq!(r.history.undo_len(), 0);
    }

    #[test]
    fn notes_go_to_their_own_track() {
        let mut r = rig(true, 0.0);
        r.play(Bass, 36, 0.0, 10.0);
        assert_eq!(r.notes(Bass).len(), 1);
        assert!(r.notes(Chords).is_empty());
    }

    #[test]
    fn reset_checkpoint_starts_a_new_undo_step_in_the_same_cycle() {
        let mut r = rig(true, 0.0);
        r.play(Chords, 60, 0.0, 10.0);
        r.rec.reset_checkpoint();
        r.play(Chords, 62, 100.0, 110.0);
        assert_eq!(r.history.undo_len(), 2);
    }

    #[test]
    fn ctx_comes_from_the_project() {
        let mut p = Project::default();
        p.quantize = false;
        p.swing = 0.4;
        let c = RecordCtx::from_project(&p);
        assert_eq!((c.loop_ticks, c.quantize, c.swing), (768, false, 0.4));
    }
}
