//! The bar along the top: transport, tempo, key, loop length, global effects, latency.

use eframe::egui::{self, Color32, ComboBox, RichText};

use super::COMMAND_KEY;
use super::knob::knob;
use crate::audio::device::DeviceInfo;
use crate::audio::engine::LIMITER_LOOKAHEAD_S;
use crate::audio::protocol::AudioCommand;
use crate::music::scale::Scale;
use crate::project::{DelayTime, LoopBars};
use crate::session::{Session, UiRequest};

pub const NOTE_NAMES: [&str; 12] = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];
const PLAYING_GREEN: Color32 = Color32::from_rgb(90, 200, 120);
const REC_RED: Color32 = Color32::from_rgb(200, 40, 40);

pub fn transport_bar(
    ui: &mut egui::Ui,
    session: &mut Session,
    playhead: f64,
    info: &DeviceInfo,
    out: &mut Vec<AudioCommand>,
) -> Option<UiRequest> {
    let mut request = None;
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.horizontal(|ui| {
                let playing = session.playing;
                let play = if playing { RichText::new("■ Stop").color(PLAYING_GREEN) } else { RichText::new("▶ Play") };
                if ui.button(play).on_hover_text("Space").clicked() {
                    session.play_stop(playhead, out);
                }
                let recording = session.recording;
                let rec = RichText::new("● Rec");
                let rec = egui::Button::new(if recording { rec.color(Color32::WHITE) } else { rec })
                    .fill(if recording { REC_RED } else { Color32::TRANSPARENT });
                if ui.add(rec).on_hover_text("Enter").clicked() {
                    session.toggle_record(playhead, out);
                }
            });
            ui.checkbox(&mut session.project.metronome, "Metronome");
            ui.checkbox(&mut session.project.quantize, "Quantize");
        });
        ui.vertical(|ui| {
            if ui.button("Save").on_hover_text(format!("{COMMAND_KEY}+S")).clicked() {
                request = Some(UiRequest::Save);
            }
            if ui.button("Open").on_hover_text(format!("{COMMAND_KEY}+O")).clicked() {
                request = Some(UiRequest::Open);
            }
        });
        ui.separator();

        knob(ui, &mut session.project.tempo_bpm, 60.0, 200.0, 110.0, "BPM");
        knob(ui, &mut session.project.swing, 0.0, 1.0, 0.0, "Swing");
        ui.separator();

        ui.vertical(|ui| {
            ui.label("Key");
            let root = &mut session.project.root;
            ComboBox::from_id_salt("key").width(60.0).selected_text(NOTE_NAMES[*root as usize % 12]).show_ui(ui, |ui| {
                for (i, name) in NOTE_NAMES.into_iter().enumerate() {
                    ui.selectable_value(root, i as u8, name);
                }
            });
            let scale = &mut session.project.scale;
            ComboBox::from_id_salt("scale").width(110.0).selected_text(scale.name()).show_ui(ui, |ui| {
                for s in Scale::ALL {
                    ui.selectable_value(scale, s, s.name());
                }
            });
        });
        ui.separator();

        ui.vertical(|ui| {
            ui.label("Loop");
            ui.horizontal(|ui| {
                for bars in LoopBars::ALL {
                    let selected = session.project.loop_bars == bars;
                    let label = ui.selectable_label(selected, bars.bars().to_string());
                    if label.on_hover_text(format!("{} bar loop", bars.bars())).clicked() {
                        session.set_loop_bars(bars);
                    }
                }
            });
        });
        ui.separator();

        ui.vertical(|ui| {
            ui.label("Delay time");
            let time = &mut session.project.fx.delay_time;
            ComboBox::from_id_salt("delay_time").width(90.0).selected_text(time.name()).show_ui(ui, |ui| {
                for t in DelayTime::ALL {
                    ui.selectable_value(time, t, t.name());
                }
            });
        });
        knob(ui, &mut session.project.fx.feedback, 0.0, 0.9, 0.4, "Feedback");
        knob(ui, &mut session.project.fx.master, 0.0, 1.0, 0.8, "Master");
        ui.separator();

        ui.vertical(|ui| {
            ui.label(RichText::new(latency_text(session.latency_ms, info)).small());
            if let Some(warning) = latency_warning(info) {
                ui.label(RichText::new(warning).small().color(Color32::from_rgb(240, 170, 60)));
            }
            if let Some(status) = &session.status {
                ui.label(RichText::new(status).small());
            }
        });
    });
    request
}

/// `Latency ≈ total ms (key→audio q, buffer b, limiter l, output o)`.
pub fn latency_text(queue_ms: Option<f32>, info: &DeviceInfo) -> String {
    let buffer_ms = info.buffer_frames.map(|f| f as f32 * 1_000.0 / info.sample_rate as f32);
    let limiter_ms = LIMITER_LOOKAHEAD_S * 1_000.0;
    let fmt = |v: Option<f32>| v.map_or("?".to_owned(), |v| format!("{v:.1}"));
    let total = queue_ms.unwrap_or(0.0) + buffer_ms.unwrap_or(0.0) + limiter_ms + info.output_latency_ms;
    format!(
        "Latency ≈ {total:.1} ms (key→audio {}, buffer {}, limiter {limiter_ms:.1}, output {:.1})",
        fmt(queue_ms),
        fmt(buffer_ms),
        info.output_latency_ms
    )
}

/// Above this much output latency, playing live feels late.
const HIGH_OUTPUT_LATENCY_MS: f32 = 40.0;

/// A warning when the output device itself is slow, which is usually Bluetooth.
pub fn latency_warning(info: &DeviceInfo) -> Option<&'static str> {
    (info.output_latency_ms > HIGH_OUTPUT_LATENCY_MS)
        .then_some("Output is slow (Bluetooth?). For live playing use wired headphones or the laptop speakers.")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(output_latency_ms: f32) -> DeviceInfo {
        DeviceInfo { sample_rate: 48_000, buffer_frames: Some(128), output_latency_ms }
    }

    #[test]
    fn bluetooth_latency_is_flagged() {
        assert!(latency_warning(&info(206.0)).is_some());
        assert!(latency_warning(&info(8.0)).is_none());
    }

    #[test]
    fn latency_text_adds_up_the_parts() {
        assert_eq!(
            latency_text(Some(1.0), &info(5.0)),
            "Latency ≈ 9.7 ms (key→audio 1.0, buffer 2.7, limiter 1.0, output 5.0)"
        );
        assert_eq!(
            latency_text(None, &info(5.0)),
            "Latency ≈ 8.7 ms (key→audio ?, buffer 2.7, limiter 1.0, output 5.0)"
        );
    }
}
