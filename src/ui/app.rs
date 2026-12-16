//! The window: routes keys to the session before egui's widgets see them, and lays out the panels.

use std::time::Instant;

use eframe::egui::{self, Event};

use super::drum_grid::drum_grid;
use super::note_grid::note_grid;
use super::snapshot::Snapshot;
use super::tracks::track_panel;
use super::transport::transport_bar;
use crate::audio::device::AudioHandle;
use crate::audio::protocol::AudioCommand;
use crate::input::map_key;
use crate::project::{Project, TrackId};
use crate::session::{Session, UiRequest};

pub struct GrooveboxApp {
    session: Session,
    audio: AudioHandle,
    cmds: Vec<AudioCommand>,
    pending_request: Option<UiRequest>,
    /// Whether the window had focus last frame, so held keys are released once when it's lost.
    had_focus: bool,
    snapshot: Option<Snapshot>,
}

impl GrooveboxApp {
    pub fn new(_cc: &eframe::CreationContext<'_>, mut audio: AudioHandle) -> Self {
        let mut session = Session::new(Project::default());
        let mut cmds = Vec::new();
        session.startup(&mut cmds);
        audio.send_all(&mut cmds);
        let snapshot = Snapshot::from_env();
        if snapshot.is_some()
            && let Some(i) = Snapshot::track_from_env()
        {
            session.selected = TrackId::ALL[i];
        }
        GrooveboxApp { session, audio, cmds, pending_request: None, had_focus: true, snapshot }
    }
}

impl eframe::App for GrooveboxApp {
    fn raw_input_hook(&mut self, _ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        let now = Instant::now();
        let playhead = self.audio.playhead();
        let mut focused = raw_input.focused;
        let (session, cmds, request) = (&mut self.session, &mut self.cmds, &mut self.pending_request);
        raw_input.events.retain(|ev| match *ev {
            Event::Key { key, physical_key, pressed, repeat, modifiers, .. } => {
                // Physical keys, so the layout is the same whatever the keyboard language.
                let key = physical_key.unwrap_or(key);
                if let Some(req) = session.key(key, pressed, repeat, modifiers, now, playhead, cmds) {
                    *request = Some(req);
                }
                // Widgets never see our keys, so Space can't press a focused button.
                map_key(key, modifiers).is_none()
            }
            Event::WindowFocused(false) => {
                focused = false;
                true
            }
            _ => true,
        });
        if !focused && self.had_focus {
            self.session.release_all_keys(&mut self.cmds);
        }
        self.had_focus = focused;
        self.audio.send_all(&mut self.cmds);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let session = &mut self.session;
        self.audio.poll_events(|ev| session.audio_event(ev));
        let playhead = self.audio.playhead();
        let info = self.audio.info();

        egui::Panel::top("transport")
            .show(ui, |ui| transport_bar(ui, &mut self.session, playhead, &info, &mut self.cmds));
        egui::Panel::left("tracks").resizable(false).exact_size(270.0).show(ui, |ui| track_panel(ui, &mut self.session));
        let grid_playhead = self.session.playing.then_some(playhead);
        egui::CentralPanel::default().show(ui, |ui| {
            let session = &mut self.session;
            let loop_ticks = session.project.loop_ticks();
            if session.selected == TrackId::Drums {
                let pattern = &session.project.track(TrackId::Drums).pattern;
                if let Some((step, drum)) = drum_grid(ui, pattern, loop_ticks, grid_playhead) {
                    session.drum_cell_clicked(step, drum);
                }
            } else {
                let track = session.selected;
                let (root, scale) = (session.project.root, session.project.scale);
                let octave = session.live.octave(track);
                let pattern = &session.project.track(track).pattern;
                let edits = note_grid(ui, pattern, loop_ticks, root, scale, octave, grid_playhead);
                for edit in edits {
                    session.apply_note_edit(track, edit);
                }
            }
        });

        self.session.sync(&mut self.cmds);
        self.audio.send_all(&mut self.cmds);
        if self.session.playing {
            ui.ctx().request_repaint();
        }
        if let Some(snapshot) = &mut self.snapshot {
            snapshot.tick(ui.ctx());
        }
    }
}
