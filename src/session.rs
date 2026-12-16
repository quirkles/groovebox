//! The UI thread's controller: owns the project, turns input into audio commands,
//! and keeps the audio thread in step with the project.

use std::path::{Path, PathBuf};
use std::time::Instant;

use eframe::egui::{Key, Modifiers};

use crate::audio::protocol::{AudioCommand, AudioEvent};
use crate::audio::sync::{diff_commands, full_sync};
use crate::input::{Action, LiveInput, PlayCtx};
use crate::project::edit::{cycle_drum_step, resize_loop};
use crate::project::file;
use crate::music::timing::TICKS_PER_STEP;
use crate::project::selection::{self, Clipboard, NoteKey, Selection, notes_in_bars};
use crate::project::{History, LoopBars, NORMAL_VELOCITY, Note, Pattern, Project, TrackId};
use crate::record::{RecordCtx, Recorder};
use crate::ui::NoteEdit;

/// Things only the window can do, such as opening a file dialog.
#[derive(Debug, PartialEq)]
pub enum UiRequest {
    Save,
    Open,
}

pub struct Session {
    pub project: Project,
    pub history: History,
    pub recorder: Recorder,
    pub live: LiveInput,
    pub selected: TrackId,
    pub playing: bool,
    pub recording: bool,
    pub latency_ms: Option<f32>,
    pub status: Option<String>,
    pub file_path: Option<PathBuf>,
    /// The bar under the mouse pointer over a grid or bar strip; set by the UI every frame.
    pub paste_bar: Option<u32>,
    selection: Option<Selection>,
    clipboard: Option<Clipboard>,
    /// While the selection is being dragged: its track, and the pattern and selected keys from before the drag.
    drag_base: Option<(TrackId, Pattern, Vec<NoteKey>)>,
    /// What the audio thread was last told.
    sent: Project,
}

impl Session {
    pub fn new(project: Project) -> Self {
        Session {
            sent: project.clone(),
            project,
            history: History::default(),
            recorder: Recorder::default(),
            live: LiveInput::new(),
            selected: TrackId::Chords,
            playing: false,
            recording: false,
            latency_ms: None,
            status: None,
            file_path: None,
            paste_bar: None,
            selection: None,
            clipboard: None,
            drag_base: None,
        }
    }

    /// Tells a fresh audio thread everything.
    pub fn startup(&mut self, out: &mut Vec<AudioCommand>) {
        full_sync(&self.project, out);
        self.sent = self.project.clone();
    }

    #[allow(clippy::too_many_arguments)]
    pub fn key(
        &mut self,
        key: Key,
        pressed: bool,
        repeat: bool,
        mods: Modifiers,
        at: Instant,
        playhead: f64,
        out: &mut Vec<AudioCommand>,
    ) -> Option<UiRequest> {
        let ctx = PlayCtx {
            selected: self.selected,
            root: self.project.root,
            scale: self.project.scale,
            chord_mode: self.project.chord_mode,
        };
        let mut actions = Vec::new();
        self.live.key(key, pressed, repeat, mods, &ctx, &mut actions);
        let mut request = None;
        for action in actions {
            match action {
                Action::NoteOn { track, pitch } => {
                    out.push(AudioCommand::NoteOn { track, pitch, velocity: NORMAL_VELOCITY, key_time: Some(at) });
                }
                Action::NoteOff { track, pitch } => out.push(AudioCommand::NoteOff { track, pitch }),
                Action::SelectTrack(track) => self.select_track(track),
                Action::ToggleMute(track) => {
                    let params = &mut self.project.track_mut(track).params;
                    params.muted = !params.muted;
                }
                Action::PlayStop => self.play_stop(playhead, out),
                Action::ToggleRecord => self.toggle_record(playhead, out),
                Action::Undo => self.undo(),
                Action::Redo => self.redo(),
                Action::Save => request = Some(UiRequest::Save),
                Action::Open => request = Some(UiRequest::Open),
                Action::Copy => self.copy_selection(),
                Action::Cut => self.cut_selection(),
                Action::Paste => self.paste(),
                Action::SelectAll => self.select_all(),
                Action::DeleteSelection => self.delete_selection(),
                Action::ClearSelection => self.clear_selection(),
            }
        }
        request
    }

    /// For when keys may be released without us hearing about it (focus lost, a dialog opening).
    pub fn release_all_keys(&mut self, out: &mut Vec<AudioCommand>) {
        let mut actions = Vec::new();
        self.live.release_all(&mut actions);
        for action in actions {
            if let Action::NoteOff { track, pitch } = action {
                out.push(AudioCommand::NoteOff { track, pitch });
            }
        }
        out.push(AudioCommand::AllLiveNotesOff);
    }

    /// A modal dialog swallows key releases, so let go of everything first.
    pub fn prepare_for_dialog(&mut self, out: &mut Vec<AudioCommand>) {
        self.release_all_keys(out);
    }

    /// Swaps in a loaded project: stops, disarms, forgets undo history, and tells the audio thread everything.
    pub fn load_project(&mut self, project: Project, path: PathBuf, out: &mut Vec<AudioCommand>) {
        self.release_all_keys(out);
        if self.playing {
            out.push(AudioCommand::Stop);
            self.playing = false;
        }
        if self.recording {
            out.push(AudioCommand::SetRecording(false));
            self.recording = false;
        }
        self.project = project;
        self.history = History::default();
        self.selection = None;
        self.drag_base = None;
        self.recorder.begin_session();
        self.startup(out);
        self.file_path = Some(path);
    }

    /// Opens a file; on failure the current project stays and `status` says why.
    pub fn open_path(&mut self, path: &Path, out: &mut Vec<AudioCommand>) {
        match file::load(path) {
            Ok(project) => {
                self.load_project(project, path.to_path_buf(), out);
                self.status = Some(format!("Opened {}", file_name(path)));
            }
            Err(err) => self.status = Some(format!("Couldn't open {}: {err:#}", file_name(path))),
        }
    }

    /// Saves to the current file if there is one; false means a dialog is needed.
    /// Takes no command list: a plain save never interrupts what's playing.
    pub fn quick_save(&mut self) -> bool {
        let Some(path) = self.file_path.clone() else { return false };
        self.save_to(&path);
        true
    }

    pub fn save_to(&mut self, path: &Path) {
        match file::save(&self.project, path) {
            Ok(()) => {
                self.status = Some(format!("Saved {}", file_name(path)));
                self.file_path = Some(path.to_path_buf());
            }
            Err(err) => self.status = Some(format!("Couldn't save: {err:#}")),
        }
    }

    /// Arms or disarms recording. Disarming writes down any notes still held.
    pub fn toggle_record(&mut self, playhead: f64, out: &mut Vec<AudioCommand>) {
        if self.recording {
            self.flush_recorder(playhead);
            out.push(AudioCommand::SetRecording(false));
        } else {
            self.recorder.begin_session();
            out.push(AudioCommand::SetRecording(true));
        }
        self.recording = !self.recording;
    }

    pub fn undo(&mut self) {
        if let Some(prev) = self.history.undo(&self.project.note_state()) {
            self.project.restore(prev);
        }
        self.selection = None;
        self.drag_base = None;
        // The next recorded note starts a fresh undo step.
        self.recorder.reset_checkpoint();
    }

    pub fn redo(&mut self) {
        if let Some(next) = self.history.redo(&self.project.note_state()) {
            self.project.restore(next);
        }
        self.selection = None;
        self.drag_base = None;
        self.recorder.reset_checkpoint();
    }

    pub fn clear_track(&mut self, track: TrackId) {
        self.history.checkpoint(&self.project.note_state());
        self.project.track_mut(track).pattern.clear();
        self.selection = None;
        self.drag_base = None;
        self.recorder.reset_checkpoint();
    }

    /// Add, Delete and BeginDrag take an undo checkpoint; Move and Resize don't,
    /// so a whole drag is one undo step.
    pub fn apply_note_edit(&mut self, track: TrackId, edit: NoteEdit) {
        if matches!(edit, NoteEdit::BeginSelectionDrag | NoteEdit::MoveSelection { .. } | NoteEdit::EndSelectionDrag) {
            self.drag_selection(track, edit);
            self.recorder.reset_checkpoint();
            return;
        }
        let loop_ticks = self.project.loop_ticks();
        let state = self.project.note_state();
        let pattern = &mut self.project.track_mut(track).pattern;
        match edit {
            NoteEdit::Add { start, pitch } if start < loop_ticks => {
                self.history.checkpoint(&state);
                let len = TICKS_PER_STEP.min(loop_ticks - start);
                pattern.insert(Note { start, len, pitch, velocity: NORMAL_VELOCITY });
            }
            NoteEdit::Add { .. } => {}
            NoteEdit::Delete { start, pitch } => {
                if let Some(i) = pattern.find(start, pitch) {
                    self.history.checkpoint(&state);
                    pattern.remove_at(i);
                }
            }
            NoteEdit::BeginDrag => self.history.checkpoint(&state),
            NoteEdit::Move { from, to } => {
                if let Some(i) = pattern.find(from.0, from.1) {
                    pattern.move_note(i, to.0, to.1, loop_ticks);
                }
            }
            NoteEdit::Resize { at, len } => {
                if let Some(i) = pattern.find(at.0, at.1) {
                    pattern.set_len(i, len, loop_ticks);
                }
            }
            // Handled by drag_selection above.
            NoteEdit::BeginSelectionDrag | NoteEdit::MoveSelection { .. } | NoteEdit::EndSelectionDrag => {}
        }
        self.recorder.reset_checkpoint();
    }

    /// Off → on → accent → off. Undoable.
    pub fn drum_cell_clicked(&mut self, step: u32, drum: u8) {
        self.history.checkpoint(&self.project.note_state());
        cycle_drum_step(&mut self.project.track_mut(TrackId::Drums).pattern, step, drum);
        self.recorder.reset_checkpoint();
    }

    /// Longer loops repeat what's there; shorter ones drop what falls off the end. Undoable.
    pub fn set_loop_bars(&mut self, bars: LoopBars) {
        if bars == self.project.loop_bars {
            return;
        }
        let mut state = self.project.note_state();
        self.history.checkpoint(&state);
        resize_loop(&mut state, bars);
        self.project.restore(state);
        self.selection = None;
        self.drag_base = None;
        self.recorder.reset_checkpoint();
    }

    /// Starting while armed counts in for a bar. Stopping writes down any notes still held.
    pub fn play_stop(&mut self, playhead: f64, out: &mut Vec<AudioCommand>) {
        if self.playing {
            self.flush_recorder(playhead);
            out.push(AudioCommand::Stop);
        } else {
            self.recorder.begin_session();
            out.push(AudioCommand::Play { count_in: self.recording });
        }
        self.playing = !self.playing;
    }

    fn flush_recorder(&mut self, playhead: f64) {
        let ctx = RecordCtx::from_project(&self.project);
        self.recorder.flush(playhead, &ctx, &mut self.project, &mut self.history);
    }

    pub fn audio_event(&mut self, ev: AudioEvent) {
        match ev {
            AudioEvent::LatencySample { queue_ms } => self.latency_ms = Some(queue_ms),
            // Freed here, on the UI thread, so the audio thread never has to.
            AudioEvent::Garbage(pattern) => drop(pattern),
            AudioEvent::Played(raw) => {
                if self.recording {
                    let ctx = RecordCtx::from_project(&self.project);
                    self.recorder.handle(raw, &ctx, &mut self.project, &mut self.history);
                }
            }
        }
    }

    /// Switches the track on screen. The selection belongs to the old track, so it goes.
    pub fn select_track(&mut self, track: TrackId) {
        self.selected = track;
        self.selection = None;
        self.drag_base = None;
    }

    /// The selection, if it belongs to the track on screen.
    fn selection_here(&self) -> Option<&Selection> {
        self.selection.as_ref().filter(|s| s.track == self.selected)
    }

    fn set_selection(&mut self, keys: Vec<NoteKey>, bars: Vec<u32>) {
        self.selection = (!keys.is_empty() || !bars.is_empty()).then(|| Selection { track: self.selected, keys, bars });
    }

    /// Each step of dragging the selection starts again from the pattern as it was before the drag,
    /// so notes the selection passes over come back once it has moved on.
    fn drag_selection(&mut self, track: TrackId, edit: NoteEdit) {
        match edit {
            NoteEdit::BeginSelectionDrag => {
                let keys = self.selected_keys();
                if !keys.is_empty() {
                    self.history.checkpoint(&self.project.note_state());
                    self.drag_base = Some((track, self.project.track(track).pattern.clone(), keys));
                }
            }
            NoteEdit::MoveSelection { d_steps, d_pitch } => {
                // A drag only ever moves notes on the track it started on.
                let Some((_, base, keys)) = self.drag_base.as_ref().filter(|(t, _, _)| *t == track) else { return };
                let loop_ticks = self.project.loop_ticks();
                let pattern = &mut self.project.track_mut(track).pattern;
                *pattern = base.clone();
                let moved = selection::move_keys(pattern, keys, d_steps, d_pitch, loop_ticks);
                self.set_selection(moved, Vec::new());
            }
            NoteEdit::EndSelectionDrag => self.drag_base = None,
            _ => {}
        }
    }

    /// The selected notes on the track on screen, only those that still exist.
    pub fn selected_keys(&self) -> Vec<NoteKey> {
        let Some(sel) = self.selection_here() else { return Vec::new() };
        let pattern = &self.project.track(self.selected).pattern;
        if sel.bars.is_empty() {
            sel.keys.iter().copied().filter(|&(start, pitch)| pattern.find(start, pitch).is_some()).collect()
        } else {
            // Worked out afresh, so notes recorded into a selected bar since count too.
            notes_in_bars(pattern, &sel.bars)
        }
    }

    /// The whole bars selected on the track on screen.
    pub fn selected_bars(&self) -> Vec<u32> {
        self.selection_here().map(|s| s.bars.clone()).unwrap_or_default()
    }

    /// A box selection; empty clears.
    pub fn select_keys(&mut self, keys: Vec<NoteKey>) {
        self.set_selection(keys, Vec::new());
    }

    /// Plain click: just this bar. Shift-click: add it, or take it out if it's already selected.
    pub fn click_bar(&mut self, bar: u32, shift: bool) {
        let mut bars = if shift { self.selected_bars() } else { Vec::new() };
        match bars.iter().position(|&b| b == bar) {
            Some(i) => {
                bars.remove(i);
            }
            None => bars.push(bar),
        }
        bars.sort_unstable();
        self.set_selection(Vec::new(), bars);
    }

    /// Every bar of the loop.
    pub fn select_all(&mut self) {
        self.set_selection(Vec::new(), (0..self.project.loop_bars.bars()).collect());
    }

    pub fn clear_selection(&mut self) {
        self.selection = None;
    }

    /// One undo step. With nothing selected, does nothing.
    pub fn delete_selection(&mut self) {
        let keys = self.selected_keys();
        if keys.is_empty() {
            return;
        }
        self.history.checkpoint(&self.project.note_state());
        selection::delete(&mut self.project.track_mut(self.selected).pattern, &keys);
        // Nothing is left to point at; a selected bar left behind would quietly take in new notes.
        self.selection = None;
        self.recorder.reset_checkpoint();
    }

    pub fn copy_selection(&mut self) {
        let pattern = &self.project.track(self.selected).pattern;
        if let Some(clip) = selection::copy(pattern, &self.selected_keys(), &self.selected_bars(), self.selected.is_synth()) {
            self.clipboard = Some(clip);
        }
    }

    pub fn cut_selection(&mut self) {
        self.copy_selection();
        self.delete_selection();
    }

    /// Pastes at the bar under the pointer, or else where the copy came from. Drum hits only go to
    /// the drum track and synth notes only to synth tracks; anything else does nothing.
    pub fn paste(&mut self) {
        if !self.has_clipboard() {
            return;
        }
        let Some(clip) = &self.clipboard else { return };
        let at_bar = self.paste_bar.unwrap_or(clip.origin_bar);
        if at_bar >= self.project.loop_bars.bars() {
            return;
        }
        self.history.checkpoint(&self.project.note_state());
        let loop_ticks = self.project.loop_ticks();
        let pasted = selection::paste(&mut self.project.track_mut(self.selected).pattern, clip, at_bar, loop_ticks);
        self.set_selection(pasted, Vec::new());
        self.recorder.reset_checkpoint();
    }

    /// Whether Cmd+V would paste anything on the track on screen.
    pub fn has_clipboard(&self) -> bool {
        self.clipboard.as_ref().is_some_and(|c| c.synth == self.selected.is_synth())
    }

    /// Sends the audio thread whatever changed since it was last told.
    pub fn sync(&mut self, out: &mut Vec<AudioCommand>) {
        diff_commands(&self.sent, &self.project, out);
        self.sent = self.project.clone();
    }
}

fn file_name(path: &Path) -> String {
    path.file_name().map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::record::RawPlay;
    use Key::*;
    use TrackId::{Bass, Chords, Drums};

    const NONE: Modifiers = Modifiers::NONE;

    /// Chord mode is on by default; these tests want single notes.
    fn session() -> Session {
        Session::new(Project { chord_mode: false, ..Project::default() })
    }

    #[test]
    fn default_chord_mode_plays_triads() {
        let mut s = Session::new(Project::default());
        let (out, _) = press(&mut s, A, NONE, Instant::now());
        assert_eq!(out.len(), 3);
    }

    fn press(s: &mut Session, k: Key, mods: Modifiers, at: Instant) -> (Vec<AudioCommand>, Option<UiRequest>) {
        let mut out = vec![];
        let req = s.key(k, true, false, mods, at, 0.0, &mut out);
        (out, req)
    }

    fn off(track: TrackId, pitch: u8) -> AudioCommand {
        AudioCommand::NoteOff { track, pitch }
    }

    #[test]
    fn key_a_sends_note_on_with_timestamp() {
        let mut s = session();
        let at = Instant::now();
        let (out, _) = press(&mut s, A, NONE, at);
        assert_eq!(out, [AudioCommand::NoteOn { track: Chords, pitch: 60, velocity: 0.8, key_time: Some(at) }]);
    }

    #[test]
    fn releasing_a_key_sends_note_off() {
        let mut s = session();
        press(&mut s, A, NONE, Instant::now());
        let mut out = vec![];
        s.key(A, false, false, NONE, Instant::now(), 0.0, &mut out);
        assert_eq!(out, [off(Chords, 60)]);
    }

    #[test]
    fn space_plays_and_stops() {
        let mut s = session();
        let (out, _) = press(&mut s, Space, NONE, Instant::now());
        assert_eq!(out, [AudioCommand::Play { count_in: false }]);
        assert!(s.playing);
        let (out2, _) = press(&mut s, Space, NONE, Instant::now());
        assert_eq!(out2, [AudioCommand::Stop]);
        assert!(!s.playing);
    }

    #[test]
    fn number_keys_select_tracks() {
        let mut s = session();
        press(&mut s, Num3, NONE, Instant::now());
        let (out, _) = press(&mut s, A, NONE, Instant::now());
        assert_eq!(s.selected, Bass);
        assert!(matches!(out[..], [AudioCommand::NoteOn { track: Bass, pitch: 36, .. }]));
    }

    #[test]
    fn shift_number_toggles_mute_and_syncs() {
        let mut s = session();
        s.startup(&mut vec![]);
        press(&mut s, Num1, Modifiers::SHIFT, Instant::now());
        let mut out = vec![];
        s.sync(&mut out);
        assert!(s.project.track(Chords).params.muted);
        assert!(matches!(out[..], [AudioCommand::SetTrackParams { track: Chords, .. }]));
    }

    #[test]
    fn save_and_open_go_to_the_ui() {
        let mut s = session();
        let (out, req) = press(&mut s, S, Modifiers::COMMAND, Instant::now());
        assert_eq!(req, Some(UiRequest::Save));
        assert!(out.is_empty());
        let (_, req) = press(&mut s, O, Modifiers::COMMAND, Instant::now());
        assert_eq!(req, Some(UiRequest::Open));
    }

    #[test]
    fn release_all_keys_stops_held_notes() {
        let mut s = session();
        press(&mut s, A, NONE, Instant::now());
        press(&mut s, S, NONE, Instant::now());
        let mut out = vec![];
        s.release_all_keys(&mut out);
        assert_eq!(out, [off(Chords, 60), off(Chords, 62), AudioCommand::AllLiveNotesOff]);
    }

    #[test]
    fn latency_events_are_kept() {
        let mut s = session();
        s.audio_event(AudioEvent::LatencySample { queue_ms: 1.5 });
        assert_eq!(s.latency_ms, Some(1.5));
    }

    #[test]
    fn startup_sends_full_sync() {
        let mut s = session();
        let mut out = vec![];
        s.startup(&mut out);
        assert_eq!(out.len(), 17);
    }

    #[test]
    fn sync_sends_nothing_when_unchanged() {
        let mut s = session();
        s.startup(&mut vec![]);
        let mut out = vec![];
        s.sync(&mut out);
        assert!(out.is_empty());
    }

    #[test]
    fn scale_setting_reaches_the_keys() {
        let mut s = session();
        s.project.scale = crate::music::scale::Scale::Major;
        s.project.chord_mode = false;
        let (out, _) = press(&mut s, W, NONE, Instant::now());
        assert!(matches!(out[..], [AudioCommand::NoteOn { pitch: 60, .. }]));
    }

    fn played(s: &mut Session, pitch: u8, on: bool, abs_tick: f64) {
        s.audio_event(AudioEvent::Played(RawPlay { track: Chords, pitch, on, abs_tick }));
    }

    /// Armed and playing.
    fn recording_session() -> Session {
        let mut s = session();
        s.startup(&mut vec![]);
        s.toggle_record(0.0, &mut vec![]);
        s.play_stop(0.0, &mut vec![]);
        s
    }

    fn chords(s: &Session) -> &[Note] {
        s.project.track(Chords).pattern.notes()
    }

    #[test]
    fn armed_play_starts_with_count_in() {
        let mut s = session();
        let (mut a, mut b) = (vec![], vec![]);
        s.toggle_record(0.0, &mut a);
        assert_eq!(a, [AudioCommand::SetRecording(true)]);
        s.play_stop(0.0, &mut b);
        assert_eq!(b, [AudioCommand::Play { count_in: true }]);
    }

    #[test]
    fn unarmed_play_has_no_count_in() {
        let mut s = session();
        let mut b = vec![];
        s.play_stop(0.0, &mut b);
        assert_eq!(b, [AudioCommand::Play { count_in: false }]);
    }

    #[test]
    fn recorded_notes_land_in_the_pattern_and_sync() {
        let mut s = recording_session();
        played(&mut s, 60, true, 50.0);
        played(&mut s, 60, false, 70.0);
        assert_eq!(chords(&s), &[Note { start: 48, len: 24, pitch: 60, velocity: 0.8 }]);
        let mut out = vec![];
        s.sync(&mut out);
        assert!(matches!(out[..], [AudioCommand::SetPattern { track: Chords, .. }]));
    }

    #[test]
    fn played_notes_are_ignored_when_not_recording() {
        let mut s = session();
        s.play_stop(0.0, &mut vec![]);
        played(&mut s, 60, true, 50.0);
        played(&mut s, 60, false, 70.0);
        assert!(chords(&s).is_empty());
    }

    #[test]
    fn undo_removes_last_cycle_and_redo_restores() {
        let mut s = recording_session();
        played(&mut s, 60, true, 50.0);
        played(&mut s, 60, false, 70.0);
        played(&mut s, 62, true, 800.0);
        played(&mut s, 62, false, 820.0);
        assert_eq!(chords(&s).len(), 2);
        s.undo();
        assert_eq!(chords(&s).len(), 1);
        s.redo();
        assert_eq!(chords(&s).len(), 2);
    }

    #[test]
    fn stopping_flushes_held_notes() {
        let mut s = recording_session();
        played(&mut s, 60, true, 96.0);
        let mut out = vec![];
        s.play_stop(150.0, &mut out);
        assert_eq!(out, [AudioCommand::Stop]);
        assert_eq!((chords(&s)[0].start, chords(&s)[0].len), (96, 48));
    }

    #[test]
    fn disarming_flushes_held_notes() {
        let mut s = recording_session();
        played(&mut s, 60, true, 96.0);
        let mut out = vec![];
        s.toggle_record(150.0, &mut out);
        assert_eq!(out, [AudioCommand::SetRecording(false)]);
        assert_eq!((chords(&s)[0].start, chords(&s)[0].len), (96, 48));
    }

    #[test]
    fn clear_is_undoable() {
        let mut s = session();
        s.clear_track(Drums);
        assert!(s.project.track(Drums).pattern.notes().is_empty());
        s.undo();
        assert_eq!(s.project.track(Drums).pattern, Project::default().track(Drums).pattern);
    }

    #[test]
    fn cmd_z_undoes() {
        let mut s = recording_session();
        played(&mut s, 60, true, 50.0);
        played(&mut s, 60, false, 70.0);
        press(&mut s, Z, Modifiers::COMMAND, Instant::now());
        assert!(chords(&s).is_empty());
    }

    #[test]
    fn enter_arms_recording() {
        let mut s = session();
        let (out, _) = press(&mut s, Enter, NONE, Instant::now());
        assert_eq!(out, [AudioCommand::SetRecording(true)]);
        assert!(s.recording);
    }

    fn kicks(s: &Session) -> usize {
        s.project.track(Drums).pattern.notes().iter().filter(|n| n.pitch == 0).count()
    }

    #[test]
    fn loop_change_is_undoable() {
        let mut s = session();
        s.set_loop_bars(LoopBars::Four);
        assert_eq!(kicks(&s), 16);
        assert_eq!(s.project.loop_bars, LoopBars::Four);
        s.undo();
        assert_eq!((kicks(&s), s.project.loop_bars), (8, LoopBars::Two));
    }

    #[test]
    fn same_loop_length_adds_no_undo_step() {
        let mut s = session();
        s.set_loop_bars(LoopBars::Two);
        assert_eq!(s.history.undo_len(), 0);
    }

    #[test]
    fn scale_change_keeps_recorded_notes() {
        let mut s = session();
        s.project.track_mut(Chords).pattern.insert(Note { start: 0, len: 24, pitch: 61, velocity: 0.8 });
        s.startup(&mut vec![]);
        s.project.scale = crate::music::scale::Scale::Major;
        let mut out = vec![];
        s.sync(&mut out);
        assert!(out.iter().all(|c| !matches!(c, AudioCommand::SetPattern { .. })));
        assert_eq!(chords(&s)[0].pitch, 61);
    }

    #[test]
    fn drum_click_is_undoable() {
        let mut s = session();
        s.project.track_mut(Drums).pattern.clear();
        s.drum_cell_clicked(1, 0);
        assert_eq!(s.project.track(Drums).pattern.notes(), [Note { start: 24, len: 24, pitch: 0, velocity: 0.8 }]);
        s.undo();
        assert!(s.project.track(Drums).pattern.notes().is_empty());
    }

    fn chord_keys(s: &Session) -> Vec<(u32, u8)> {
        chords(s).iter().map(|n| (n.start, n.pitch)).collect()
    }

    #[test]
    fn a_drag_is_one_undo_step() {
        let mut s = session();
        s.project.track_mut(Chords).pattern.insert(Note { start: 0, len: 24, pitch: 60, velocity: 0.8 });
        let u = s.history.undo_len();
        s.apply_note_edit(Chords, NoteEdit::BeginDrag);
        s.apply_note_edit(Chords, NoteEdit::Move { from: (0, 60), to: (24, 60) });
        s.apply_note_edit(Chords, NoteEdit::Move { from: (24, 60), to: (48, 62) });
        assert_eq!(chord_keys(&s), [(48, 62)]);
        assert_eq!(s.history.undo_len(), u + 1);
        s.undo();
        assert_eq!(chord_keys(&s), [(0, 60)]);
    }

    #[test]
    fn add_and_delete_are_undoable() {
        let mut s = session();
        s.apply_note_edit(Chords, NoteEdit::Add { start: 24, pitch: 64 });
        assert_eq!(chords(&s), [Note { start: 24, len: 24, pitch: 64, velocity: 0.8 }]);
        s.apply_note_edit(Chords, NoteEdit::Delete { start: 24, pitch: 64 });
        assert!(chords(&s).is_empty());
        s.undo();
        assert_eq!(chords(&s).len(), 1);
        s.undo();
        assert!(chords(&s).is_empty());
    }

    #[test]
    fn resize_clamps_to_loop() {
        let mut s = session();
        s.project.track_mut(Chords).pattern.insert(Note { start: 720, len: 24, pitch: 60, velocity: 0.8 });
        s.apply_note_edit(Chords, NoteEdit::BeginDrag);
        s.apply_note_edit(Chords, NoteEdit::Resize { at: (720, 60), len: 999 });
        assert_eq!(chords(&s)[0].len, 48);
    }

    #[test]
    fn edits_to_missing_notes_do_nothing() {
        let mut s = session();
        s.apply_note_edit(Chords, NoteEdit::Delete { start: 0, pitch: 60 });
        s.apply_note_edit(Chords, NoteEdit::Move { from: (0, 60), to: (24, 60) });
        assert!(chords(&s).is_empty());
        assert_eq!(s.history.undo_len(), 0);
    }

    fn set_pattern_count(out: &[AudioCommand]) -> usize {
        out.iter().filter(|c| matches!(c, AudioCommand::SetPattern { .. })).count()
    }

    #[test]
    fn dialog_releases_held_keys() {
        let mut s = session();
        press(&mut s, A, NONE, Instant::now());
        let mut out = vec![];
        s.prepare_for_dialog(&mut out);
        assert_eq!(out, [off(Chords, 60), AudioCommand::AllLiveNotesOff]);
    }

    #[test]
    fn load_replaces_project_and_clears_history() {
        let mut s = session();
        s.clear_track(Drums);
        assert_eq!(s.history.undo_len(), 1);
        let other = Project { tempo_bpm: 90.0, ..Project::default() };
        let mut out = vec![];
        s.load_project(other.clone(), PathBuf::from("song.groove"), &mut out);
        assert_eq!(s.project, other);
        assert_eq!(s.history.undo_len(), 0);
        assert_eq!(set_pattern_count(&out), 4);
        assert_eq!(s.file_path, Some(PathBuf::from("song.groove")));
    }

    #[test]
    fn load_while_playing_stops() {
        let mut s = recording_session();
        let mut out = vec![];
        s.load_project(Project::default(), PathBuf::from("x.groove"), &mut out);
        assert!(out.contains(&AudioCommand::Stop));
        assert!(out.contains(&AudioCommand::SetRecording(false)));
        assert!(!s.playing && !s.recording);
    }

    #[test]
    fn failed_open_keeps_current_project() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("bad.groove");
        std::fs::write(&path, "not json").unwrap();
        let mut s = session();
        s.project.tempo_bpm = 123.0;
        let before = s.project.clone();
        let mut out = vec![];
        s.open_path(&path, &mut out);
        assert_eq!(s.project, before);
        assert!(s.status.as_deref().unwrap().starts_with("Couldn't open bad.groove"));
        assert!(out.is_empty());
    }

    #[test]
    fn save_then_open_round_trips() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("loop.groove");
        let mut s = session();
        s.project.tempo_bpm = 97.0;
        s.save_to(&path);
        assert_eq!(s.status.as_deref(), Some("Saved loop.groove"));
        assert_eq!(s.file_path.as_deref(), Some(path.as_path()));
        let mut t = Session::new(Project::default());
        let mut out = vec![];
        t.open_path(&path, &mut out);
        assert_eq!(t.project.tempo_bpm, 97.0);
    }

    #[test]
    fn failed_save_says_so() {
        let mut s = session();
        s.save_to(Path::new("/no/such/dir/loop.groove"));
        assert!(s.status.as_deref().unwrap().starts_with("Couldn't save"));
        assert_eq!(s.file_path, None);
    }

    #[test]
    fn quick_save_needs_a_known_path() {
        let mut s = session();
        assert!(!s.quick_save());
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("loop.groove");
        s.file_path = Some(path.clone());
        s.project.tempo_bpm = 101.0;
        assert!(s.quick_save());
        assert_eq!(file::load(&path).unwrap().tempo_bpm, 101.0);
    }

    const BAR: u32 = crate::music::timing::TICKS_PER_BAR;
    const CMD: Modifiers = Modifiers::COMMAND;

    fn note_at(start: u32, pitch: u8) -> Note {
        Note { start, len: TICKS_PER_STEP, pitch, velocity: NORMAL_VELOCITY }
    }

    fn add(s: &mut Session, track: TrackId, notes: &[Note]) {
        for &n in notes {
            s.project.track_mut(track).pattern.insert(n);
        }
    }

    fn keys(s: &Session, track: TrackId) -> Vec<NoteKey> {
        s.project.track(track).pattern.notes().iter().map(|n| (n.start, n.pitch)).collect()
    }

    #[test]
    fn select_all_then_delete_is_one_undo_step() {
        let mut s = session();
        add(&mut s, Chords, &[note_at(0, 60), note_at(BAR, 64)]);
        press(&mut s, A, CMD, Instant::now());
        press(&mut s, Backspace, NONE, Instant::now());
        assert!(keys(&s, Chords).is_empty());
        s.undo();
        assert_eq!(keys(&s, Chords), [(0, 60), (BAR, 64)]);
    }

    #[test]
    fn switching_tracks_clears_the_selection_but_keeps_the_clipboard() {
        let mut s = session();
        add(&mut s, Chords, &[note_at(48, 60)]);
        s.select_all();
        s.copy_selection();
        s.select_track(Bass);
        s.select_track(Chords);
        assert!(s.selected_keys().is_empty());
        assert!(s.has_clipboard());
    }

    #[test]
    fn paste_goes_to_the_bar_under_the_pointer() {
        let mut s = session();
        add(&mut s, Chords, &[note_at(48, 60)]);
        s.click_bar(0, false);
        s.copy_selection();
        s.paste_bar = Some(1);
        s.paste();
        assert_eq!(keys(&s, Chords), [(48, 60), (BAR + 48, 60)]);
        assert_eq!(s.selected_keys(), [(BAR + 48, 60)]);
    }

    #[test]
    fn paste_without_the_pointer_goes_back_where_it_came_from() {
        let mut s = session();
        s.select_track(TrackId::Lead);
        add(&mut s, TrackId::Lead, &[note_at(BAR + 96, 72)]);
        s.click_bar(1, false);
        s.copy_selection();
        s.select_track(Bass);
        s.paste_bar = None;
        s.paste();
        assert_eq!(keys(&s, Bass), [(BAR + 96, 72)]);
    }

    #[test]
    fn drums_do_not_paste_into_a_synth_track() {
        let mut s = session();
        s.select_track(Drums);
        add(&mut s, Drums, &[note_at(0, 0)]);
        s.select_all();
        s.copy_selection();
        s.select_track(Bass);
        s.paste();
        assert!(keys(&s, Bass).is_empty());
        assert_eq!(s.history.undo_len(), 0);
    }

    #[test]
    fn cut_copies_then_deletes() {
        let mut s = session();
        add(&mut s, Chords, &[note_at(0, 60)]);
        s.select_keys(vec![(0, 60)]);
        s.cut_selection();
        assert!(keys(&s, Chords).is_empty());
        s.paste_bar = Some(1);
        s.paste();
        assert_eq!(keys(&s, Chords), [(BAR, 60)]);
    }

    #[test]
    fn shift_clicking_a_bar_adds_or_removes_it() {
        let mut s = session();
        s.click_bar(0, false);
        s.click_bar(1, true);
        assert_eq!(s.selected_bars(), [0, 1]);
        s.click_bar(0, true);
        assert_eq!(s.selected_bars(), [1]);
        s.click_bar(0, false);
        assert_eq!(s.selected_bars(), [0]);
    }

    #[test]
    fn undo_loop_change_clear_and_open_each_clear_the_selection() {
        let mut s = session();
        add(&mut s, Chords, &[note_at(0, 60)]);
        let reset = |s: &mut Session| s.select_keys(vec![(0, 60)]);
        reset(&mut s);
        s.undo();
        assert!(s.selected_keys().is_empty());
        reset(&mut s);
        s.set_loop_bars(LoopBars::Four);
        assert!(s.selected_keys().is_empty());
        reset(&mut s);
        s.clear_track(Chords);
        assert!(s.selected_keys().is_empty());
        add(&mut s, Chords, &[note_at(0, 60)]);
        reset(&mut s);
        s.load_project(s.project.clone(), PathBuf::from("song.groove"), &mut vec![]);
        assert!(s.selected_keys().is_empty());
    }

    #[test]
    fn deleted_notes_drop_out_of_the_selection() {
        let mut s = session();
        add(&mut s, Chords, &[note_at(0, 60), note_at(24, 62)]);
        s.select_keys(vec![(0, 60), (24, 62)]);
        s.apply_note_edit(Chords, NoteEdit::Delete { start: 0, pitch: 60 });
        assert_eq!(s.selected_keys(), [(24, 62)]);
    }

    #[test]
    fn dragging_a_selection_over_a_note_leaves_that_note_alone() {
        let mut s = session();
        add(&mut s, Chords, &[note_at(0, 62), note_at(24, 62)]);
        s.select_keys(vec![(0, 62)]);
        s.apply_note_edit(Chords, NoteEdit::BeginSelectionDrag);
        s.apply_note_edit(Chords, NoteEdit::MoveSelection { d_steps: 1, d_pitch: 0 }); // lands on (24, 62)
        s.apply_note_edit(Chords, NoteEdit::MoveSelection { d_steps: 2, d_pitch: 0 }); // moves on past it
        s.apply_note_edit(Chords, NoteEdit::EndSelectionDrag);
        assert_eq!(keys(&s, Chords), [(24, 62), (48, 62)]);
        assert_eq!(s.selected_keys(), [(48, 62)]);
        s.undo();
        assert_eq!(keys(&s, Chords), [(0, 62), (24, 62)]);
    }

    #[test]
    fn a_selection_drag_never_reaches_another_track() {
        let mut s = session();
        add(&mut s, Chords, &[note_at(0, 60)]);
        add(&mut s, Bass, &[note_at(96, 36)]);
        s.select_keys(vec![(0, 60)]);
        s.apply_note_edit(Chords, NoteEdit::BeginSelectionDrag);
        s.select_track(Bass);
        s.apply_note_edit(Bass, NoteEdit::MoveSelection { d_steps: 1, d_pitch: 0 });
        assert_eq!(keys(&s, Bass), [(96, 36)]);
        assert_eq!(keys(&s, Chords), [(0, 60)]);
    }

    #[test]
    fn undo_mid_drag_ends_the_drag() {
        let mut s = session();
        add(&mut s, Chords, &[note_at(0, 60)]);
        s.select_keys(vec![(0, 60)]);
        s.apply_note_edit(Chords, NoteEdit::BeginSelectionDrag);
        s.apply_note_edit(Chords, NoteEdit::MoveSelection { d_steps: 1, d_pitch: 0 });
        s.undo();
        s.apply_note_edit(Chords, NoteEdit::MoveSelection { d_steps: 2, d_pitch: 0 });
        assert_eq!(keys(&s, Chords), [(0, 60)]);
    }

    #[test]
    fn deleting_selected_bars_clears_the_selection() {
        let mut s = session();
        add(&mut s, Chords, &[note_at(0, 60)]);
        s.click_bar(0, false);
        s.delete_selection();
        assert!(s.selected_bars().is_empty());
        add(&mut s, Chords, &[note_at(48, 62)]);
        assert!(s.selected_keys().is_empty());
    }

    #[test]
    fn cutting_twice_keeps_the_first_cut_on_the_clipboard() {
        let mut s = session();
        add(&mut s, Chords, &[note_at(0, 60)]);
        s.click_bar(0, false);
        s.cut_selection();
        s.cut_selection();
        s.paste_bar = Some(1);
        s.paste();
        assert_eq!(keys(&s, Chords), [(BAR, 60)]);
    }
}
