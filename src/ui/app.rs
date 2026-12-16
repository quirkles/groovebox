//! The window: routes keys to the session before egui's widgets see them, and draws the controls.

use std::time::Instant;

use eframe::egui::{self, Color32, Event, RichText};

use crate::audio::device::AudioHandle;
use crate::audio::protocol::AudioCommand;
use crate::input::map_key;
use crate::project::{Project, TrackId};
use crate::session::{Session, UiRequest};

const REC_RED: Color32 = Color32::from_rgb(200, 40, 40);

pub struct GrooveboxApp {
    session: Session,
    audio: AudioHandle,
    cmds: Vec<AudioCommand>,
    pending_request: Option<UiRequest>,
    /// Whether the window had focus last frame, so held keys are released once when it's lost.
    had_focus: bool,
}

impl GrooveboxApp {
    pub fn new(_cc: &eframe::CreationContext<'_>, mut audio: AudioHandle) -> Self {
        let mut session = Session::new(Project::default());
        let mut cmds = Vec::new();
        session.startup(&mut cmds);
        audio.send_all(&mut cmds);
        GrooveboxApp { session, audio, cmds, pending_request: None, had_focus: true }
    }

    fn top_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let playing = self.session.playing;
            if ui.button(if playing { "■ Stop" } else { "▶ Play" }).clicked() {
                self.session.play_stop(self.audio.playhead(), &mut self.cmds);
            }
            if playing {
                ui.label(RichText::new("● playing").color(Color32::from_rgb(90, 200, 120)));
            } else {
                ui.label(RichText::new("stopped").weak());
            }
            let rec = RichText::new("● Rec");
            let rec = if self.session.recording { rec.color(Color32::WHITE) } else { rec };
            let rec_button = egui::Button::new(rec).fill(if self.session.recording { REC_RED } else { Color32::TRANSPARENT });
            if ui.add(rec_button).clicked() {
                self.session.toggle_record(self.audio.playhead(), &mut self.cmds);
            }
            ui.checkbox(&mut self.session.project.metronome, "Metronome");
            ui.checkbox(&mut self.session.project.quantize, "Quantize");
            ui.separator();

            for (i, track) in TrackId::ALL.into_iter().enumerate() {
                let mut text = RichText::new(format!("{} {}", i + 1, track.name()));
                if self.session.project.track(track).params.muted {
                    text = text.weak().strikethrough();
                }
                if ui.selectable_label(self.session.selected == track, text).clicked() {
                    self.session.selected = track;
                }
            }
            ui.separator();
            ui.label(self.latency_text());
        });
    }

    fn latency_text(&self) -> String {
        let info = self.audio.info();
        let buffer_ms = info.buffer_frames.map(|f| f as f32 * 1_000.0 / info.sample_rate as f32);
        let fmt = |v: Option<f32>| v.map_or("?".to_owned(), |v| format!("{v:.1}"));
        let total = self.session.latency_ms.unwrap_or(0.0) + buffer_ms.unwrap_or(0.0) + info.output_latency_ms;
        format!(
            "Latency ≈ {total:.1} ms (key→audio {}, buffer {}, output {:.1})",
            fmt(self.session.latency_ms),
            fmt(buffer_ms),
            info.output_latency_ms
        )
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

        egui::Panel::top("top_bar").show(ui, |ui| self.top_bar(ui));

        self.session.sync(&mut self.cmds);
        self.audio.send_all(&mut self.cmds);
        if self.session.playing {
            ui.ctx().request_repaint();
        }
    }
}
