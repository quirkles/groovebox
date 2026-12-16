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
use crate::project::{History, LoopBars, NORMAL_VELOCITY, Note, Project, TrackId};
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
                Action::SelectTrack(track) => self.selected = track,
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
        // The next recorded note starts a fresh undo step.
        self.recorder.reset_checkpoint();
    }

    pub fn redo(&mut self) {
        if let Some(next) = self.history.redo(&self.project.note_state()) {
            self.project.restore(next);
        }
        self.recorder.reset_checkpoint();
    }

    pub fn clear_track(&mut self, track: TrackId) {
        self.history.checkpoint(&self.project.note_state());
        self.project.track_mut(track).pattern.clear();
        self.recorder.reset_checkpoint();
    }

    /// Add, Delete and BeginDrag take an undo checkpoint; Move and Resize don't,
    /// so a whole drag is one undo step.
    pub fn apply_note_edit(&mut self, track: TrackId, edit: NoteEdit) {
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
}
