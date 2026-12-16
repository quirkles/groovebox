//! Selecting notes, and copying, pasting, deleting and moving them. Pure rules over a `Pattern`;
//! the session decides when to apply them and takes the undo checkpoints.

use super::model::{Note, Pattern, TrackId};
use crate::music::timing::{TICKS_PER_BAR, TICKS_PER_STEP};

/// (start tick, pitch): unique within a pattern.
pub type NoteKey = (u32, u8);

#[derive(Clone, Debug, PartialEq)]
pub struct Selection {
    pub track: TrackId,
    pub keys: Vec<NoteKey>,
    /// Whole bars (0-based, sorted) when made from the bar strip or Cmd+A; empty for a box.
    pub bars: Vec<u32>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Clipboard {
    /// Copied from a synth track (true) or the drum track (false).
    pub synth: bool,
    /// The first bar the copy came from.
    pub origin_bar: u32,
    /// Starts are relative to the first tick of `origin_bar`.
    pub notes: Vec<Note>,
    /// Whole bars copied, relative to `origin_bar`; empty for a box copy.
    pub bar_offsets: Vec<u32>,
}

/// Keys of every note that starts in one of `bars`, at any pitch, in pattern order.
pub fn notes_in_bars(pattern: &Pattern, bars: &[u32]) -> Vec<NoteKey> {
    pattern.notes().iter().filter(|n| bars.contains(&(n.start / TICKS_PER_BAR))).map(key).collect()
}

/// None when there is nothing to copy (no keys and no bars). With bars, `origin_bar` is the
/// lowest bar; without, it is the bar of the earliest note.
pub fn copy(pattern: &Pattern, keys: &[NoteKey], bars: &[u32], synth: bool) -> Option<Clipboard> {
    let notes: Vec<Note> = pattern.notes().iter().filter(|n| keys.contains(&key(n))).copied().collect();
    // Pattern order is by start, so the first note is the earliest.
    let origin_bar = match bars.iter().min() {
        Some(&bar) => bar,
        None => notes.first()?.start / TICKS_PER_BAR,
    };
    let base = origin_bar * TICKS_PER_BAR;
    let mut bar_offsets: Vec<u32> = bars.iter().map(|b| b - origin_bar).collect();
    bar_offsets.sort_unstable();
    bar_offsets.dedup();
    let notes = notes.into_iter().map(|n| Note { start: n.start - base, ..n }).collect();
    Some(Clipboard { synth, origin_bar, notes, bar_offsets })
}

pub fn delete(pattern: &mut Pattern, keys: &[NoteKey]) {
    for &(start, pitch) in keys {
        if let Some(i) = pattern.find(start, pitch) {
            pattern.remove_at(i);
        }
    }
}

/// Pastes with `origin_bar` landing on `at_bar`. Whole-bar clips first empty each destination bar
/// (`at_bar + offset`) inside the loop. Notes starting at or past `loop_ticks` are dropped, notes
/// running past it are shortened. Returns the pasted keys in pattern order.
pub fn paste(pattern: &mut Pattern, clip: &Clipboard, at_bar: u32, loop_ticks: u32) -> Vec<NoteKey> {
    let destinations: Vec<u32> = clip.bar_offsets.iter().map(|o| at_bar + o).filter(|b| b * TICKS_PER_BAR < loop_ticks).collect();
    let replaced = notes_in_bars(pattern, &destinations);
    delete(pattern, &replaced);
    let base = at_bar * TICKS_PER_BAR;
    let mut pasted = Vec::new();
    for note in &clip.notes {
        let start = base + note.start;
        if start >= loop_ticks {
            continue;
        }
        pattern.insert(Note { start, len: note.len.min(loop_ticks - start), ..*note });
        pasted.push((start, note.pitch));
    }
    pasted.sort_unstable();
    pasted
}

/// Moves the notes by whole steps and semitones, clamping the deltas so every note stays inside
/// the loop (start + len ≤ loop_ticks) and pitch 0..=127. Removes them all, then inserts them
/// moved, so a moved note replaces only a note it lands on. Returns the new keys in pattern order.
pub fn move_keys(pattern: &mut Pattern, keys: &[NoteKey], d_steps: i32, d_pitch: i32, loop_ticks: u32) -> Vec<NoteKey> {
    let notes: Vec<Note> = pattern.notes().iter().filter(|n| keys.contains(&key(n))).copied().collect();
    let (Some(min_start), Some(max_end)) = (notes.iter().map(|n| n.start).min(), notes.iter().map(|n| n.start + n.len).max()) else {
        return Vec::new();
    };
    let (min_pitch, max_pitch) = (notes.iter().map(|n| n.pitch).min().unwrap_or(0), notes.iter().map(|n| n.pitch).max().unwrap_or(0));
    let step = TICKS_PER_STEP as i64;
    let earliest = -((min_start as i64) / step);
    let latest = ((loop_ticks as i64 - max_end as i64).div_euclid(step)).max(0);
    let d_ticks = (d_steps as i64).clamp(earliest, latest) * step;
    let d_pitch = d_pitch.clamp(-(min_pitch as i32), 127 - max_pitch as i32);
    delete(pattern, &notes.iter().map(key).collect::<Vec<_>>());
    let mut moved: Vec<NoteKey> = notes
        .iter()
        .map(|n| {
            let note = Note { start: (n.start as i64 + d_ticks) as u32, pitch: (n.pitch as i32 + d_pitch) as u8, ..*n };
            pattern.insert(note);
            key(&note)
        })
        .collect();
    moved.sort_unstable();
    moved.dedup();
    moved
}

fn key(note: &Note) -> NoteKey {
    (note.start, note.pitch)
}

#[cfg(test)]
mod tests {
    use super::*;

    const BAR: u32 = TICKS_PER_BAR;

    fn n(start: u32, pitch: u8) -> Note {
        Note { start, len: TICKS_PER_STEP, pitch, velocity: 0.8 }
    }

    fn pat(notes: &[Note]) -> Pattern {
        let mut p = Pattern::default();
        for &note in notes {
            p.insert(note);
        }
        p
    }

    fn keys(p: &Pattern) -> Vec<NoteKey> {
        p.notes().iter().map(|n| (n.start, n.pitch)).collect()
    }

    #[test]
    fn bars_take_notes_starting_in_them_at_any_pitch() {
        let p = pat(&[n(0, 10), n(BAR - 24, 120), n(BAR, 60), Note { len: BAR, ..n(BAR / 2, 64) }]);
        assert_eq!(notes_in_bars(&p, &[0]), [(0, 10), (BAR / 2, 64), (BAR - 24, 120)]);
        assert_eq!(notes_in_bars(&p, &[1]), [(BAR, 60)]);
    }

    #[test]
    fn box_copy_keeps_each_notes_place_in_its_bar() {
        let mut p = pat(&[n(BAR + 96, 60), n(BAR + 192, 62)]);
        let clip = copy(&p, &[(BAR + 96, 60), (BAR + 192, 62)], &[], true).unwrap();
        assert_eq!(clip.origin_bar, 1);
        assert_eq!(paste(&mut p, &clip, 3, 4 * BAR), [(3 * BAR + 96, 60), (3 * BAR + 192, 62)]);
        assert_eq!(p.notes().len(), 4);
    }

    #[test]
    fn box_paste_adds_alongside_what_is_there() {
        let mut p = pat(&[n(0, 60), n(BAR + 48, 67)]);
        let clip = copy(&p, &[(0, 60)], &[], true).unwrap();
        paste(&mut p, &clip, 1, 2 * BAR);
        assert_eq!(keys(&p), [(0, 60), (BAR, 60), (BAR + 48, 67)]);
    }

    #[test]
    fn whole_bars_replace_what_is_there() {
        let mut p = pat(&[n(0, 60), n(BAR + 48, 67)]);
        let clip = copy(&p, &notes_in_bars(&p, &[0]), &[0], true).unwrap();
        paste(&mut p, &clip, 1, 2 * BAR);
        assert_eq!(keys(&p), [(0, 60), (BAR, 60)]);
    }

    #[test]
    fn an_empty_copied_bar_clears_its_destination() {
        let mut p = pat(&[n(BAR, 60)]);
        let clip = copy(&p, &[], &[0], true).unwrap();
        paste(&mut p, &clip, 1, 2 * BAR);
        assert!(p.notes().is_empty());
    }

    #[test]
    fn only_the_bars_copied_are_replaced() {
        let mut p = pat(&[n(0, 60), n(2 * BAR, 64), n(2 * BAR + 24, 50), n(3 * BAR + 48, 70)]);
        let clip = copy(&p, &notes_in_bars(&p, &[0, 2]), &[0, 2], true).unwrap();
        paste(&mut p, &clip, 1, 4 * BAR);
        assert_eq!(keys(&p), [(0, 60), (BAR, 60), (2 * BAR, 64), (2 * BAR + 24, 50), (3 * BAR, 64), (3 * BAR + 24, 50)]);
    }

    #[test]
    fn paste_drops_what_falls_past_the_loop_and_trims_what_runs_over() {
        let p = pat(&[Note { len: 96, ..n(BAR - 48, 60) }, n(BAR + 24, 62)]);
        let clip = copy(&p, &notes_in_bars(&p, &[0, 1]), &[0, 1], true).unwrap();
        let mut one_bar = Pattern::default();
        assert_eq!(paste(&mut one_bar, &clip, 0, BAR), [(BAR - 48, 60)]);
        assert_eq!(one_bar.notes()[0].len, 48);
    }

    #[test]
    fn copying_nothing_gives_no_clipboard() {
        assert_eq!(copy(&Pattern::default(), &[], &[], true), None);
    }

    #[test]
    fn delete_removes_only_the_keys_given() {
        let mut p = pat(&[n(0, 60), n(24, 62), n(48, 64)]);
        delete(&mut p, &[(0, 60), (48, 64), (96, 1)]);
        assert_eq!(keys(&p), [(24, 62)]);
    }

    #[test]
    fn moving_keeps_the_group_inside_the_loop_and_pitch_range() {
        let mut p = pat(&[n(24, 126), n(96, 120), n(BAR, 0)]);
        assert_eq!(move_keys(&mut p, &[(24, 126), (96, 120)], -5, 5, 2 * BAR), [(0, 127), (72, 121)]);
        assert!(p.find(BAR, 0).is_some());
        assert_eq!(move_keys(&mut p, &[(BAR, 0)], 100, -3, 2 * BAR), [(2 * BAR - 24, 0)]);
    }

    #[test]
    fn a_moved_note_replaces_one_it_lands_on() {
        let mut p = pat(&[n(0, 60), n(24, 60)]);
        assert_eq!(move_keys(&mut p, &[(0, 60)], 1, 0, BAR), [(24, 60)]);
        assert_eq!(p.notes().len(), 1);
    }
}
