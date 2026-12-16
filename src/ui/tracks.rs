//! The panel down the left: pick a track, mute it, and shape its sound.

use std::sync::LazyLock;

use eframe::egui::{self, ComboBox, RichText};

use super::knob::knob;
use crate::audio::drums::kits;
use crate::audio::synth::presets_for;
use crate::project::{Project, TrackId};
use crate::session::Session;

/// Double-clicking a knob resets it to the value a new project starts with.
static DEFAULTS: LazyLock<Project> = LazyLock::new(Project::default);

pub fn track_panel(ui: &mut egui::Ui, session: &mut Session) {
    ui.add_space(4.0);
    for (i, track) in TrackId::ALL.into_iter().enumerate() {
        ui.horizontal(|ui| {
            let label = RichText::new(format!("{} {}", i + 1, track.name())).size(16.0);
            if ui.selectable_label(session.selected == track, label).clicked() {
                session.selected = track;
            }
            let muted = &mut session.project.track_mut(track).params.muted;
            if ui.add(egui::Button::selectable(*muted, "M")).on_hover_text("Mute (Shift + number)").clicked() {
                *muted = !*muted;
            }
        });
    }
    ui.separator();

    let track = session.selected;
    ui.heading(track.name());
    preset_combo(ui, session, track);
    ui.add_space(6.0);

    let defaults = DEFAULTS.track(track).params;
    let params = &mut session.project.track_mut(track).params;
    ui.horizontal(|ui| {
        knob(ui, &mut params.volume, 0.0, 1.0, defaults.volume, "Volume");
        knob(ui, &mut params.filter, -1.0, 1.0, 0.0, "Filter")
            .on_hover_text("Left: low-pass (darker). Right: high-pass (thinner).");
        knob(ui, &mut params.reverb, 0.0, 1.0, defaults.reverb, "Reverb");
        knob(ui, &mut params.delay, 0.0, 1.0, defaults.delay, "Delay");
    });
    ui.horizontal(|ui| {
        if track.is_synth() {
            knob(ui, &mut params.attack, 0.0, 1.0, 0.5, "Attack");
            knob(ui, &mut params.release, 0.0, 1.0, 0.5, "Release");
        } else {
            knob(ui, &mut params.tune, 0.0, 1.0, 0.5, "Tune");
            knob(ui, &mut params.decay, 0.0, 1.0, 0.5, "Decay");
        }
    });
    ui.add_space(6.0);

    if track.is_synth() {
        ui.label(format!("Octave {}   (Z down, X up)", session.live.octave(track)));
    }
    if track == TrackId::Chords {
        ui.checkbox(&mut session.project.chord_mode, "Chord mode (one key plays a triad)");
    }
    ui.add_space(6.0);
    if ui.button("Clear track").on_hover_text("Undo with Cmd+Z").clicked() {
        session.clear_track(track);
    }
}

fn preset_combo(ui: &mut egui::Ui, session: &mut Session, track: TrackId) {
    let names: Vec<&str> = if track.is_synth() {
        presets_for(track).iter().map(|p| p.name).collect()
    } else {
        kits().iter().map(|k| k.name).collect()
    };
    let preset = &mut session.project.track_mut(track).preset;
    let current = names.get(*preset).copied().unwrap_or("?");
    ComboBox::from_id_salt(("preset", track.index())).width(160.0).selected_text(current).show_ui(ui, |ui| {
        for (i, name) in names.iter().enumerate() {
            ui.selectable_value(preset, i, *name);
        }
    });
}
