//! The panel down the left: pick a track, mute it, and shape its sound on pages of knobs.

use std::sync::LazyLock;

use eframe::egui::{self, ComboBox, RichText};

use super::COMMAND_KEY;
use super::knob::knob;
use super::pages::{INSERT_MIX, KnobSpec, LFO_RATE, Page, engine_labels, insert_labels, knob_rows, pages_for};
use crate::audio::drums::kits;
use crate::audio::synth::{EngineKind, index_of, library, library_by_kind};
use crate::project::{InsertType, LfoSync, LfoTrigger, LfoWave, Project, TrackId, TrackParams};
use crate::session::Session;

/// Double-clicking a knob resets it to the value a new project starts with.
static DEFAULTS: LazyLock<Project> = LazyLock::new(Project::default);

/// Where each track's selected page is kept (for this session only, not saved).
pub fn page_id(track: TrackId) -> egui::Id {
    egui::Id::unique(("page", track.index()))
}

pub fn track_panel(ui: &mut egui::Ui, session: &mut Session) {
    ui.add_space(4.0);
    for (i, track) in TrackId::ALL.into_iter().enumerate() {
        ui.horizontal(|ui| {
            let label = RichText::new(format!("{} {}", i + 1, track.name())).size(16.0);
            if ui.selectable_label(session.selected == track, label).clicked() {
                session.select_track(track);
            }
            let muted = &mut session.project.track_mut(track).params.muted;
            if ui.add(egui::Button::selectable(*muted, "M")).on_hover_text("Mute (Shift + number)").clicked() {
                *muted = !*muted;
            }
            let solo = &mut session.project.track_mut(track).params.solo;
            if ui.add(egui::Button::selectable(*solo, "S")).on_hover_text("Solo: hear only soloed tracks").clicked() {
                *solo = !*solo;
            }
        });
    }
    ui.separator();

    let track = session.selected;
    ui.heading(track.name());
    let page = page_tabs(ui, track);
    ui.add_space(6.0);

    if page == Page::Sound {
        preset_combo(ui, session, track);
        ui.add_space(4.0);
    }
    let defaults = DEFAULTS.track(track).params;
    let engine = track.is_synth().then(|| library()[index_of(track, &session.project.track(track).sound)].engine_kind());
    let params = &mut session.project.track_mut(track).params;
    match page {
        Page::Lfo => lfo_controls(ui, params, defaults),
        Page::Insert => insert_controls(ui, params, defaults),
        _ => {}
    }
    for row in knob_rows(page, track) {
        knob_row(ui, params, defaults, row);
    }
    if let (Page::Sound, Some(kind)) = (page, engine) {
        engine_row(ui, params, kind);
    }
    ui.add_space(6.0);

    if track.is_synth() {
        ui.label(format!("Octave {}   (Z down, X up)", session.live.octave(track)));
    }
    if track == TrackId::Chords {
        ui.checkbox(&mut session.project.chord_mode, "Chord mode (one key plays a triad)");
    }
    ui.add_space(6.0);
    if ui.button("Clear track").on_hover_text(format!("Undo with {COMMAND_KEY}+Z")).clicked() {
        session.clear_track(track);
    }
}

/// The row of page tabs; returns the page to show.
fn page_tabs(ui: &mut egui::Ui, track: TrackId) -> Page {
    let id = page_id(track);
    let mut page = ui.data_mut(|d| *d.get_temp_mut_or_default::<Page>(id));
    ui.horizontal(|ui| {
        for &p in pages_for(track) {
            if ui.selectable_label(page == p, p.name()).clicked() {
                page = p;
            }
        }
    });
    ui.data_mut(|d| d.insert_temp(id, page));
    page
}

fn spec_knob(ui: &mut egui::Ui, params: &mut TrackParams, mut defaults: TrackParams, spec: &KnobSpec) {
    let default = *(spec.field)(&mut defaults);
    knob(ui, (spec.field)(params), spec.min, spec.max, default, spec.label).on_hover_text(spec.hint);
}

/// Knob cells are already padded, so a row needs no gaps to fit four across the panel.
const ROW_GAP: f32 = 0.0;

fn knob_row(ui: &mut egui::Ui, params: &mut TrackParams, defaults: TrackParams, row: &[KnobSpec]) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = ROW_GAP;
        for spec in row {
            spec_knob(ui, params, defaults, spec);
        }
    });
}

/// A synth sound's own three knobs, named for its engine. Centred is the sound as it was made.
fn engine_row(ui: &mut egui::Ui, params: &mut TrackParams, kind: EngineKind) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = ROW_GAP;
        for (i, (label, hint)) in engine_labels(kind).into_iter().enumerate() {
            knob(ui, &mut params.engine[i], 0.0, 1.0, 0.5, label).on_hover_text(hint);
        }
    });
}

/// Rate (only when not synced), then Sync, Wave and Free/Note.
fn lfo_controls(ui: &mut egui::Ui, params: &mut TrackParams, defaults: TrackParams) {
    ui.horizontal(|ui| {
        ui.add_enabled_ui(params.lfo_sync == LfoSync::Off, |ui| spec_knob(ui, params, defaults, &LFO_RATE));
        ui.vertical(|ui| {
            ComboBox::from_id_salt("lfo sync")
                .width(80.0)
                .selected_text(format!("Sync {}", params.lfo_sync.name()))
                .show_ui(ui, |ui| {
                    for s in LfoSync::ALL {
                        ui.selectable_value(&mut params.lfo_sync, s, s.name());
                    }
                })
                .response
                .on_hover_text("Lock the LFO to the beat: one cycle per note length. Off uses Rate.");
            ComboBox::from_id_salt("lfo wave")
                .width(80.0)
                .selected_text(params.lfo_wave.name())
                .show_ui(ui, |ui| {
                    for w in LfoWave::ALL {
                        ui.selectable_value(&mut params.lfo_wave, w, w.name());
                    }
                })
                .response
                .on_hover_text("The LFO's shape. S&H jumps to a random level each cycle.");
            ui.horizontal(|ui| {
                for t in LfoTrigger::ALL {
                    ui.selectable_value(&mut params.lfo_trigger, t, t.name()).on_hover_text(
                        "Free: the LFO keeps running. Note: it starts again when you play after letting go of every key.",
                    );
                }
            });
        });
    });
}

/// The type, then its three knobs and Mix.
fn insert_controls(ui: &mut egui::Ui, params: &mut TrackParams, defaults: TrackParams) {
    ComboBox::from_id_salt("insert type")
        .width(120.0)
        .selected_text(params.insert.name())
        .show_ui(ui, |ui| {
            for kind in InsertType::ALL {
                ui.selectable_value(&mut params.insert, kind, kind.name());
            }
        })
        .response
        .on_hover_text("One effect on this track: distortion, bit crush, or a sweeping phaser, flanger or chorus.");
    let kind = params.insert;
    let Some(labels) = insert_labels(kind) else { return };
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = ROW_GAP;
        for (i, (label, hint)) in labels.into_iter().enumerate() {
            let value = &mut params.insert_knobs[kind.index()][i];
            knob(ui, value, 0.0, 1.0, kind.default_knobs()[i], label).on_hover_text(hint);
        }
        spec_knob(ui, params, defaults, &INSERT_MIX);
    });
}

/// Synth tracks pick a sound from the whole library, listed under its kinds; Drums pick a kit.
fn preset_combo(ui: &mut egui::Ui, session: &mut Session, track: TrackId) {
    let state = session.project.track_mut(track);
    let combo = ComboBox::from_id_salt(("preset", track.index())).width(160.0);
    if !track.is_synth() {
        let current = kits().get(state.preset).map_or("?", |k| k.name);
        combo.selected_text(current).show_ui(ui, |ui| {
            for (i, kit) in kits().iter().enumerate() {
                ui.selectable_value(&mut state.preset, i, kit.name);
            }
        });
        return;
    }
    let current = index_of(track, &state.sound);
    combo.selected_text(library()[current].name).height(480.0).show_ui(ui, |ui| {
        for (kind, sounds) in library_by_kind() {
            ui.label(RichText::new(kind.name()).weak().small());
            for i in sounds {
                if ui.selectable_label(i == current, library()[i].name).clicked() {
                    state.sound = library()[i].name.to_owned();
                }
            }
        }
    });
}
