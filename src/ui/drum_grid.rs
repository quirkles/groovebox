//! The drum grid: eight rows of drums, one column per 1/16 step. Click to cycle off → on → accent.

use eframe::egui::{self, Align2, Color32, FontId, Rect, Sense, Stroke, pos2, vec2};

use super::grid_geom::GridGeom;
use crate::audio::drums::DRUM_KINDS;
use crate::music::timing::{STEPS_PER_BAR, TICKS_PER_BAR, TICKS_PER_STEP};
use crate::project::{ACCENT_VELOCITY, Pattern};

const LABEL_W: f32 = 84.0;
const ROW_H: f32 = 32.0;
const OFF: Color32 = Color32::from_gray(42);
const OFF_BEAT: Color32 = Color32::from_gray(58);
const ON: Color32 = Color32::from_rgb(190, 110, 40);
const ACCENT: Color32 = Color32::from_rgb(255, 180, 70);
pub const PLAYHEAD: Color32 = Color32::from_rgb(120, 220, 160);
pub const BAR_LINE: Color32 = Color32::from_gray(150);

/// Draws the grid and returns the (step, drum) clicked, if any.
pub fn drum_grid(ui: &mut egui::Ui, pattern: &Pattern, loop_ticks: u32, playhead: Option<f64>) -> Option<(u32, u8)> {
    let cols = loop_ticks / TICKS_PER_STEP;
    let rows = DRUM_KINDS.len() as u32;
    let (outer, response) = ui.allocate_exact_size(vec2(ui.available_width(), rows as f32 * ROW_H), Sense::click());
    let geom = GridGeom { rect: Rect::from_min_max(pos2(outer.min.x + LABEL_W, outer.min.y), outer.max), cols, rows };
    let painter = ui.painter_at(outer);

    // Strongest velocity in each cell. Unquantized hits show in the step they fall in.
    let mut cells = vec![0.0f32; (cols * rows) as usize];
    for note in pattern.notes() {
        let col = note.start / TICKS_PER_STEP;
        if (note.pitch as u32) < rows && col < cols {
            let cell = &mut cells[(note.pitch as u32 * cols + col) as usize];
            *cell = cell.max(note.velocity);
        }
    }

    let text = ui.visuals().text_color();
    let hovered = response.hover_pos().and_then(|p| geom.cell_at(p));
    for (row, kind) in DRUM_KINDS.iter().enumerate() {
        let y = geom.cell_rect(0, row as u32).center().y;
        painter.text(pos2(outer.min.x + 6.0, y), Align2::LEFT_CENTER, kind.name(), FontId::proportional(14.0), text);
        for col in 0..cols {
            let velocity = cells[(row as u32 * cols + col) as usize];
            let mut color = if velocity >= ACCENT_VELOCITY {
                ACCENT
            } else if velocity > 0.0 {
                ON
            } else if col % 4 == 0 {
                OFF_BEAT
            } else {
                OFF
            };
            if hovered == Some((col, row as u32)) {
                color = color.gamma_multiply(1.3);
            }
            painter.rect_filled(geom.cell_rect(col, row as u32).shrink(1.5), 3.0, color);
        }
    }

    for bar in 1..cols / STEPS_PER_BAR {
        let x = geom.x_for_tick((bar * TICKS_PER_BAR) as f64);
        painter.line_segment([pos2(x, outer.min.y), pos2(x, outer.max.y)], Stroke::new(2.0, BAR_LINE));
    }
    if let Some(tick) = playhead.filter(|t| *t >= 0.0) {
        let x = geom.x_for_tick(tick % loop_ticks as f64);
        painter.line_segment([pos2(x, outer.min.y), pos2(x, outer.max.y)], Stroke::new(2.0, PLAYHEAD));
    }

    let clicked = response.clicked().then(|| response.interact_pointer_pos()).flatten();
    clicked.and_then(|p| geom.cell_at(p)).map(|(col, row)| (col, row as u8))
}
