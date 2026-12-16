//! Undo and redo, as whole snapshots of the notes and loop length.

use super::model::{LoopBars, Pattern};

#[derive(Clone, Debug, PartialEq)]
pub struct NoteState {
    pub loop_bars: LoopBars,
    pub patterns: [Pattern; 4],
}

#[derive(Default)]
pub struct History {
    undo: Vec<NoteState>,
    redo: Vec<NoteState>,
}

impl History {
    pub const LIMIT: usize = 200;

    /// Remember `current` as a state to come back to, before changing it.
    pub fn checkpoint(&mut self, current: &NoteState) {
        self.undo.push(current.clone());
        if self.undo.len() > Self::LIMIT {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    pub fn undo(&mut self, current: &NoteState) -> Option<NoteState> {
        let previous = self.undo.pop()?;
        self.redo.push(current.clone());
        Some(previous)
    }

    pub fn redo(&mut self, current: &NoteState) -> Option<NoteState> {
        let next = self.redo.pop()?;
        self.undo.push(current.clone());
        Some(next)
    }

    pub fn undo_len(&self) -> usize {
        self.undo.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::model::tests::n;

    fn with_notes(count: u32) -> NoteState {
        let mut s = NoteState { loop_bars: LoopBars::One, patterns: Default::default() };
        for i in 0..count {
            s.patterns[0].insert(n(i * 24, 60));
        }
        s
    }

    #[test]
    fn undo_then_redo_round_trips() {
        let (a, b) = (with_notes(1), with_notes(2));
        let mut h = History::default();
        h.checkpoint(&a);
        assert_eq!(h.undo(&b), Some(a.clone()));
        assert_eq!(h.redo(&a), Some(b));
    }

    #[test]
    fn checkpoint_clears_redo() {
        let (a, b) = (with_notes(1), with_notes(2));
        let mut h = History::default();
        h.checkpoint(&a);
        h.undo(&b);
        h.checkpoint(&a);
        assert_eq!(h.redo(&a), None);
    }

    #[test]
    fn empty_history_undoes_nothing() {
        assert_eq!(History::default().undo(&with_notes(1)), None);
    }

    #[test]
    fn history_is_capped() {
        let a = with_notes(1);
        let mut h = History::default();
        for _ in 0..250 {
            h.checkpoint(&a);
        }
        assert_eq!(h.undo_len(), 200);
    }
}
