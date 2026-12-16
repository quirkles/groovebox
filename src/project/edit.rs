//! Edits that change notes in more than a single-note way.

use super::history::NoteState;
use super::model::{ACCENT_VELOCITY, LoopBars, NORMAL_VELOCITY, Note, Pattern};
use crate::music::timing::TICKS_PER_STEP;

/// Click on a drum-grid cell: off → normal → accent → off.
pub fn cycle_drum_step(pattern: &mut Pattern, step: u32, drum: u8) {
    let start = step * TICKS_PER_STEP;
    match pattern.find(start, drum) {
        None => pattern.insert(Note { start, len: TICKS_PER_STEP, pitch: drum, velocity: NORMAL_VELOCITY }),
        Some(i) if pattern.notes()[i].velocity < ACCENT_VELOCITY => {
            pattern.insert(Note { velocity: ACCENT_VELOCITY, ..pattern.notes()[i] })
        }
        Some(i) => {
            pattern.remove_at(i);
        }
    }
}

/// Change the loop length. Longer repeats what's there; shorter drops notes past the end.
pub fn resize_loop(state: &mut NoteState, to: LoopBars) {
    let (from_ticks, to_ticks) = (state.loop_bars.ticks(), to.ticks());
    for pattern in &mut state.patterns {
        let mut resized = Pattern::default();
        for &note in pattern.notes() {
            if to_ticks >= from_ticks {
                for copy in 0..to_ticks / from_ticks {
                    resized.insert(Note { start: note.start + copy * from_ticks, ..note });
                }
            } else if note.start < to_ticks {
                resized.insert(Note { len: note.len.min(to_ticks - note.start), ..note });
            }
        }
        *pattern = resized;
    }
    state.loop_bars = to;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::model::tests::n;

    fn state(bars: LoopBars, note: Note) -> NoteState {
        let mut s = NoteState { loop_bars: bars, patterns: Default::default() };
        s.patterns[0].insert(note);
        s
    }

    #[test]
    fn drum_step_cycles_off_normal_accent_off() {
        let mut p = Pattern::default();
        cycle_drum_step(&mut p, 3, 1);
        assert_eq!(p.notes(), &[Note { start: 72, len: 24, pitch: 1, velocity: 0.8 }]);
        cycle_drum_step(&mut p, 3, 1);
        assert_eq!(p.notes()[0].velocity, 1.0);
        cycle_drum_step(&mut p, 3, 1);
        assert!(p.notes().is_empty());
    }

    #[test]
    fn lengthening_loop_repeats_content() {
        let mut s = state(LoopBars::One, n(0, 60));
        resize_loop(&mut s, LoopBars::Four);
        let starts: Vec<_> = s.patterns[0].notes().iter().map(|x| x.start).collect();
        assert_eq!(starts, [0, 384, 768, 1152]);
        assert_eq!(s.loop_bars, LoopBars::Four);
    }

    #[test]
    fn shortening_loop_drops_and_clamps() {
        let mut s = state(LoopBars::Two, Note { len: 48, ..n(360, 60) });
        s.patterns[0].insert(n(400, 62));
        resize_loop(&mut s, LoopBars::One);
        assert_eq!(s.patterns[0].notes(), &[Note { len: 24, ..n(360, 60) }]);
    }
}
