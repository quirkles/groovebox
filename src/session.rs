//! The UI thread's controller: owns the project, turns input into audio commands,
//! and keeps the audio thread in step with the project.

use std::path::PathBuf;
use std::time::Instant;

use eframe::egui::{Key, Modifiers};

use crate::audio::protocol::{AudioCommand, AudioEvent};
use crate::audio::sync::{diff_commands, full_sync};
use crate::input::{Action, LiveInput, PlayCtx};
use crate::project::{History, NORMAL_VELOCITY, Project, TrackId};
use crate::record::Recorder;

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
                Action::Save => request = Some(UiRequest::Save),
                Action::Open => request = Some(UiRequest::Open),
                // Not wired up yet: these arrive with loop recording.
                Action::ToggleRecord | Action::Undo | Action::Redo => {}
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

    pub fn play_stop(&mut self, _playhead: f64, out: &mut Vec<AudioCommand>) {
        if self.playing {
            out.push(AudioCommand::Stop);
        } else {
            out.push(AudioCommand::Play { count_in: false });
        }
        self.playing = !self.playing;
    }

    pub fn audio_event(&mut self, ev: AudioEvent) {
        match ev {
            AudioEvent::LatencySample { queue_ms } => self.latency_ms = Some(queue_ms),
            // Freed here, on the UI thread, so the audio thread never has to.
            AudioEvent::Garbage(pattern) => drop(pattern),
            AudioEvent::Played(_) => {}
        }
    }

    /// Sends the audio thread whatever changed since it was last told.
    pub fn sync(&mut self, out: &mut Vec<AudioCommand>) {
        diff_commands(&self.sent, &self.project, out);
        self.sent = self.project.clone();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Key::*;
    use TrackId::{Bass, Chords};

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
}
