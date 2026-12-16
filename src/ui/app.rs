//! The window: routes keys to the session before egui's widgets see them, and lays out the panels.

use std::time::Instant;

use eframe::egui::{self, Event};

use super::bar_strip::bar_strip;
use super::drum_grid::{LABEL_W as DRUM_LABEL_W, drum_grid};
use super::note_grid::{LABEL_W as NOTE_LABEL_W, note_grid};
use super::snapshot::Snapshot;
use super::tracks::{page_id, track_panel};
use super::transport::transport_bar;
use crate::audio::device::AudioHandle;
use crate::audio::protocol::AudioCommand;
use crate::input::swallows;
use crate::music::timing::TICKS_PER_STEP;
use crate::project::file::FILE_EXTENSION;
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
    /// The window title last sent, so it's only sent when it changes.
    title: String,
}

impl GrooveboxApp {
    pub fn new(cc: &eframe::CreationContext<'_>, mut audio: AudioHandle) -> Self {
        let mut session = Session::new(Project::default());
        let mut cmds = Vec::new();
        session.startup(&mut cmds);
        audio.send_all(&mut cmds);
        let snapshot = Snapshot::from_env();
        if snapshot.is_some() {
            if let Some(path) = Snapshot::project_from_env() {
                session.open_path(&path, &mut cmds);
                audio.send_all(&mut cmds);
            }
            if let Some(i) = Snapshot::track_from_env() {
                session.select_track(TrackId::ALL[i]);
            }
            if let Some(page) = Snapshot::page_from_env() {
                cc.egui_ctx.data_mut(|d| d.insert_temp(page_id(session.selected), page));
            }
            if let Some(bar) = Snapshot::select_bar_from_env() {
                session.click_bar(bar, false);
            }
        }
        GrooveboxApp {
            session,
            audio,
            cmds,
            pending_request: None,
            had_focus: true,
            snapshot,
            title: "Groovebox".to_owned(),
        }
    }

    /// Save and Open need a file dialog, which only the window can show.
    fn handle_request(&mut self, request: UiRequest) {
        // A plain save to the current file opens no dialog, so it mustn't interrupt the music.
        if request == UiRequest::Save && self.session.quick_save() {
            return;
        }
        // The dialog is modal and swallows key releases: let go of every note first.
        self.session.prepare_for_dialog(&mut self.cmds);
        self.audio.send_all(&mut self.cmds);
        let dialog = || rfd::FileDialog::new().add_filter("Groovebox", &[FILE_EXTENSION]);
        match request {
            UiRequest::Save => {
                let picked = dialog().set_file_name(format!("untitled.{FILE_EXTENSION}")).save_file();
                if let Some(picked) = picked {
                    let path = if picked.extension().is_none() { picked.with_extension(FILE_EXTENSION) } else { picked };
                    self.session.save_to(&path);
                }
            }
            UiRequest::Open => {
                if let Some(path) = dialog().pick_file() {
                    self.session.open_path(&path, &mut self.cmds);
                }
            }
        }
    }

    fn update_title(&mut self, ctx: &egui::Context) {
        let title = match &self.session.file_path {
            Some(path) => format!("{} — Groovebox", path.file_name().unwrap_or_default().to_string_lossy()),
            None => "Groovebox".to_owned(),
        };
        if title != self.title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.title = title;
        }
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
                !swallows(key, modifiers)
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

        let clicked = egui::Panel::top("transport")
            .show(ui, |ui| transport_bar(ui, &mut self.session, playhead, &info, &mut self.cmds))
            .inner;
        egui::Panel::left("tracks").resizable(false).exact_size(270.0).show(ui, |ui| track_panel(ui, &mut self.session));
        let grid_playhead = self.session.playing.then_some(playhead);
        egui::CentralPanel::default().show(ui, |ui| {
            let session = &mut self.session;
            let loop_ticks = session.project.loop_ticks();
            let cols = loop_ticks / TICKS_PER_STEP;
            // Where Cmd+V would land: the bar the pointer was over last frame, on the grid or the strip.
            let paste_target = session.paste_bar.filter(|_| session.has_clipboard());
            if session.selected == TrackId::Drums {
                let strip = bar_strip(ui, DRUM_LABEL_W, cols, &session.selected_bars(), paste_target);
                let selected = session.selected_keys();
                let pattern = &session.project.track(TrackId::Drums).pattern;
                let grid = drum_grid(ui, pattern, loop_ticks, grid_playhead, &selected);
                if let Some((bar, shift)) = strip.clicked {
                    session.click_bar(bar, shift);
                }
                if let Some(keys) = grid.select {
                    session.select_keys(keys);
                }
                if let Some((step, drum)) = grid.clicked {
                    session.drum_cell_clicked(step, drum);
                }
                session.paste_bar = strip.hovered_bar.or(grid.hovered_bar);
            } else {
                let track = session.selected;
                let (root, scale) = (session.project.root, session.project.scale);
                let octave = session.live.octave(track);
                let strip = bar_strip(ui, NOTE_LABEL_W, cols, &session.selected_bars(), paste_target);
                let selected = session.selected_keys();
                let pattern = &session.project.track(track).pattern;
                let grid = note_grid(ui, pattern, loop_ticks, root, scale, octave, grid_playhead, &selected);
                if let Some((bar, shift)) = strip.clicked {
                    session.click_bar(bar, shift);
                }
                if let Some(keys) = grid.select {
                    session.select_keys(keys);
                }
                for edit in grid.edits {
                    session.apply_note_edit(track, edit);
                }
                session.paste_bar = strip.hovered_bar.or(grid.hovered_bar);
            }
        });

        if let Some(request) = self.pending_request.take().or(clicked) {
            self.handle_request(request);
        }
        self.update_title(ui.ctx());

        self.session.sync(&mut self.cmds);
        self.audio.send_all(&mut self.cmds);
        if self.session.playing {
            // About 60 fps for the playhead. Not every frame: without vsync that would spin the CPU.
            // Key presses still get a frame straight away.
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(16));
        }
        if let Some(snapshot) = &mut self.snapshot {
            snapshot.tick(ui.ctx());
        }
    }
}
