//! Turns key presses into notes, remembering what each held key started.

use eframe::egui::{Key, Modifiers};

use super::keymap::{KeyAction, drum_for_offset, map_key};
use crate::music::scale::{Scale, snap_to_scale, triad};
use crate::project::TrackId;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action {
    NoteOn { track: TrackId, pitch: u8 },
    NoteOff { track: TrackId, pitch: u8 },
    SelectTrack(TrackId),
    ToggleMute(TrackId),
    PlayStop,
    ToggleRecord,
    Undo,
    Redo,
    Save,
    Open,
    Copy,
    Cut,
    Paste,
    SelectAll,
    DeleteSelection,
    ClearSelection,
}

/// What a key press needs to know about the project.
#[derive(Clone, Copy, Debug)]
pub struct PlayCtx {
    pub selected: TrackId,
    pub root: u8,
    pub scale: Scale,
    pub chord_mode: bool,
}

pub struct LiveInput {
    /// Each held note key, the track it played on, and the pitches it started.
    held: Vec<(Key, TrackId, Vec<u8>)>,
    octaves: [i8; 4],
}

impl Default for LiveInput {
    fn default() -> Self {
        Self::new()
    }
}

impl LiveInput {
    pub fn new() -> Self {
        LiveInput { held: Vec::new(), octaves: [4, 5, 2, 4] }
    }

    pub fn key(&mut self, key: Key, pressed: bool, repeat: bool, mods: Modifiers, ctx: &PlayCtx, out: &mut Vec<Action>) {
        if repeat {
            return;
        }
        if !pressed {
            // Releases go by what the key started, whatever has changed since.
            if let Some(i) = self.held.iter().position(|h| h.0 == key) {
                let (_, track, pitches) = self.held.remove(i);
                for pitch in pitches {
                    // Another held key (an overlapping chord) may share this pitch: it sounds until that key lets go.
                    let still_held = self.held.iter().any(|(_, t, ps)| *t == track && ps.contains(&pitch));
                    if !still_held {
                        out.push(Action::NoteOff { track, pitch });
                    }
                }
            }
            return;
        }
        if self.held.iter().any(|h| h.0 == key) {
            return;
        }
        let Some(action) = map_key(key, mods) else { return };
        let sel = ctx.selected.index();
        match action {
            KeyAction::Note(offset) => {
                let pitches = self.pitches_for(offset, ctx);
                if pitches.is_empty() {
                    return;
                }
                let track = ctx.selected;
                out.extend(pitches.iter().map(|&pitch| Action::NoteOn { track, pitch }));
                self.held.push((key, track, pitches));
            }
            KeyAction::OctaveDown => self.octaves[sel] = (self.octaves[sel] - 1).max(0),
            KeyAction::OctaveUp => self.octaves[sel] = (self.octaves[sel] + 1).min(7),
            KeyAction::SelectTrack(t) => out.push(Action::SelectTrack(t)),
            KeyAction::ToggleMute(t) => out.push(Action::ToggleMute(t)),
            KeyAction::PlayStop => out.push(Action::PlayStop),
            KeyAction::ToggleRecord => out.push(Action::ToggleRecord),
            KeyAction::Undo => out.push(Action::Undo),
            KeyAction::Redo => out.push(Action::Redo),
            KeyAction::Save => out.push(Action::Save),
            KeyAction::Open => out.push(Action::Open),
            KeyAction::Copy => out.push(Action::Copy),
            KeyAction::Cut => out.push(Action::Cut),
            KeyAction::Paste => out.push(Action::Paste),
            KeyAction::SelectAll => out.push(Action::SelectAll),
            KeyAction::DeleteSelection => out.push(Action::DeleteSelection),
            KeyAction::ClearSelection => out.push(Action::ClearSelection),
        }
    }

    fn pitches_for(&self, offset: u8, ctx: &PlayCtx) -> Vec<u8> {
        if ctx.selected == TrackId::Drums {
            return drum_for_offset(offset).into_iter().collect();
        }
        let pitch = note_pitch(offset, self.octave(ctx.selected));
        let snapped = if ctx.scale == Scale::Chromatic { pitch } else { snap_to_scale(pitch, ctx.root, ctx.scale) };
        if ctx.chord_mode && ctx.selected == TrackId::Chords {
            let mut chord = triad(snapped, ctx.root, ctx.scale).to_vec();
            chord.dedup(); // near the top, notes clamped to 127 can repeat
            chord
        } else {
            vec![snapped]
        }
    }

    pub fn release_all(&mut self, out: &mut Vec<Action>) {
        let mut released: Vec<(TrackId, u8)> = Vec::new();
        for (_, track, pitches) in self.held.drain(..) {
            for pitch in pitches {
                if !released.contains(&(track, pitch)) {
                    released.push((track, pitch));
                    out.push(Action::NoteOff { track, pitch });
                }
            }
        }
    }

    pub fn octave(&self, track: TrackId) -> i8 {
        self.octaves[track.index()]
    }
}

/// MIDI pitch for a note key: octave 4 puts A on middle C (60).
pub fn note_pitch(offset: u8, octave: i8) -> u8 {
    (12 * (octave.max(0) as u32 + 1) + offset as u32).min(127) as u8
}

#[cfg(test)]
mod tests {
    use super::*;
    use Key::*;
    use TrackId::{Bass, Chords, Drums, Lead};

    struct T {
        live: LiveInput,
        ctx: PlayCtx,
    }

    fn t() -> T {
        T { live: LiveInput::new(), ctx: PlayCtx { selected: Chords, root: 0, scale: Scale::Chromatic, chord_mode: false } }
    }

    impl T {
        fn key(&mut self, k: Key, pressed: bool, repeat: bool, mods: Modifiers) -> Vec<Action> {
            let mut out = vec![];
            self.live.key(k, pressed, repeat, mods, &self.ctx, &mut out);
            out
        }
        fn press(&mut self, k: Key) -> Vec<Action> {
            self.key(k, true, false, Modifiers::NONE)
        }
        fn release(&mut self, k: Key) -> Vec<Action> {
            self.key(k, false, false, Modifiers::NONE)
        }
        fn cmd(&mut self, k: Key) -> Vec<Action> {
            self.key(k, true, false, Modifiers::COMMAND)
        }
        fn cmd_shift(&mut self, k: Key) -> Vec<Action> {
            self.key(k, true, false, Modifiers::COMMAND | Modifiers::SHIFT)
        }
        fn shift(&mut self, k: Key) -> Vec<Action> {
            self.key(k, true, false, Modifiers::SHIFT)
        }
        /// Presses and releases `k`, returning the one pitch it played.
        fn pitch_of(&mut self, k: Key) -> u8 {
            let on = self.press(k);
            self.release(k);
            match on[..] {
                [Action::NoteOn { pitch, .. }] => pitch,
                _ => panic!("{k:?} played {on:?}"),
            }
        }
        fn release_all(&mut self) -> Vec<Action> {
            let mut out = vec![];
            self.live.release_all(&mut out);
            out
        }
    }

    fn pitches(actions: &[Action]) -> Vec<u8> {
        actions
            .iter()
            .map(|a| match *a {
                Action::NoteOn { pitch, .. } | Action::NoteOff { pitch, .. } => pitch,
                other => panic!("not a note: {other:?}"),
            })
            .collect()
    }

    fn off(track: TrackId, pitch: u8) -> Action {
        Action::NoteOff { track, pitch }
    }

    #[test]
    fn a_plays_c4_on_chords() {
        assert_eq!(t().press(A), [Action::NoteOn { track: Chords, pitch: 60 }]);
    }

    #[test]
    fn sharps_and_upper_keys() {
        let mut t = t();
        assert_eq!(t.pitch_of(W), 61);
        assert_eq!(t.pitch_of(K), 72);
        assert_eq!(t.pitch_of(Semicolon), 76);
    }

    #[test]
    fn key_repeat_is_ignored() {
        let mut t = t();
        t.press(A);
        assert!(t.key(A, true, true, Modifiers::NONE).is_empty());
        assert!(t.press(A).is_empty(), "pressing a held key again is ignored too");
    }

    #[test]
    fn release_goes_to_the_track_that_was_pressed() {
        let mut t = t();
        t.press(A);
        t.ctx.selected = Lead;
        assert_eq!(t.release(A), [off(Chords, 60)]);
    }

    #[test]
    fn release_ignores_octave_and_scale_changes() {
        let mut t = t();
        t.press(W);
        t.press(X);
        t.ctx.scale = Scale::Major;
        assert_eq!(t.release(W), [off(Chords, 61)]);
    }

    #[test]
    fn chord_mode_plays_and_releases_a_triad() {
        let mut t = t();
        t.ctx.chord_mode = true;
        t.ctx.scale = Scale::Major;
        assert_eq!(pitches(&t.press(A)), [60, 64, 67]);
        assert_eq!(pitches(&t.release(A)), [60, 64, 67]);
    }

    #[test]
    fn chord_mode_is_chords_only() {
        let mut t = t();
        t.ctx.chord_mode = true;
        t.ctx.selected = Lead;
        assert_eq!(t.pitch_of(A), 72);
    }

    #[test]
    fn scale_snaps_played_notes() {
        let mut t = t();
        t.ctx.scale = Scale::Major;
        assert_eq!(t.press(W), [Action::NoteOn { track: Chords, pitch: 60 }]);
    }

    #[test]
    fn drums_use_white_keys() {
        let mut t = t();
        t.ctx.selected = Drums;
        assert_eq!(t.press(A), [Action::NoteOn { track: Drums, pitch: 0 }]);
        assert_eq!(t.pitch_of(K), 7);
        assert!(t.press(W).is_empty());
    }

    #[test]
    fn drums_ignore_octave() {
        let mut t = t();
        t.ctx.selected = Drums;
        t.press(X);
        t.release(X);
        assert_eq!(t.pitch_of(S), 1);
    }

    #[test]
    fn release_all_stops_everything_held() {
        let mut t = t();
        t.press(A);
        t.press(S);
        t.ctx.selected = Bass;
        t.press(D);
        assert_eq!(t.release_all(), [off(Chords, 60), off(Chords, 62), off(Bass, 40)]);
        assert!(t.release(A).is_empty(), "nothing is held any more");
    }

    #[test]
    fn command_shortcuts_dont_play_notes() {
        let mut t = t();
        assert_eq!(t.cmd(S), [Action::Save]);
        assert_eq!(t.cmd(Z), [Action::Undo]);
        assert_eq!(t.cmd_shift(Z), [Action::Redo]);
        assert_eq!(t.cmd(O), [Action::Open]);
    }

    #[test]
    fn transport_and_track_keys() {
        let mut t = t();
        assert_eq!(t.press(Space), [Action::PlayStop]);
        assert_eq!(t.press(Enter), [Action::ToggleRecord]);
        assert_eq!(t.press(Num2), [Action::SelectTrack(Lead)]);
        assert_eq!(t.shift(Num4), [Action::ToggleMute(Drums)]);
    }

    #[test]
    fn octave_keys_clamp() {
        let mut t = t();
        for _ in 0..10 {
            t.press(Z);
            t.release(Z);
        }
        assert_eq!(t.live.octave(Chords), 0);
        for _ in 0..10 {
            t.press(X);
            t.release(X);
        }
        assert_eq!(t.live.octave(Chords), 7);
    }

    #[test]
    fn lead_and_bass_default_octaves() {
        let mut t = t();
        t.ctx.selected = Lead;
        assert_eq!(t.pitch_of(A), 72);
        t.ctx.selected = Bass;
        assert_eq!(t.pitch_of(A), 36);
    }

    #[test]
    fn actions_fire_on_press_only() {
        let mut t = t();
        t.press(Space);
        assert!(t.release(Space).is_empty());
    }

    #[test]
    fn top_pitch_is_capped() {
        assert_eq!(note_pitch(16, 7), 112);
        assert_eq!(note_pitch(16, 12), 127);
    }

    #[test]
    fn overlapping_chords_keep_shared_notes() {
        let mut t = t();
        t.ctx.chord_mode = true;
        t.ctx.scale = Scale::Major;
        t.press(A);
        assert_eq!(pitches(&t.press(D)), [64, 67, 71]);
        assert_eq!(pitches(&t.release(A)), [60], "64 and 67 are still held by D");
        assert_eq!(pitches(&t.release(D)), [64, 67, 71]);
    }

    #[test]
    fn release_all_sends_each_pitch_once() {
        let mut t = t();
        t.ctx.chord_mode = true;
        t.ctx.scale = Scale::Major;
        t.press(A);
        t.press(D);
        assert_eq!(pitches(&t.release_all()), [60, 64, 67, 71]);
    }

    #[test]
    fn clipboard_keys_become_actions() {
        let mut t = t();
        assert_eq!(t.cmd(C), [Action::Copy]);
        assert_eq!(t.cmd(X), [Action::Cut]);
        assert_eq!(t.cmd(V), [Action::Paste]);
        assert_eq!(t.cmd(A), [Action::SelectAll]);
        assert_eq!(t.press(Backspace), [Action::DeleteSelection]);
        assert_eq!(t.press(Escape), [Action::ClearSelection]);
    }
}
