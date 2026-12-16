//! The drum grid: eight rows of drums, one column per 1/16 step. Click to cycle off → on → accent.
//! Drag to box-select hits.

use eframe::egui::{self, Align2, Color32, FontId, Rect, Sense, Stroke, StrokeKind, pos2, vec2};

use super::grid_geom::GridGeom;
use super::note_grid::{BOX_EDGE, BOX_FILL, BoxDrag, SELECTED_OUTLINE};
use crate::audio::drums::DRUM_KINDS;
use crate::music::timing::{STEPS_PER_BAR, TICKS_PER_BAR, TICKS_PER_STEP};
use crate::project::selection::NoteKey;
use crate::project::{ACCENT_VELOCITY, Note, Pattern};

pub const LABEL_W: f32 = 84.0;
const ROW_H: f32 = 32.0;
const OFF: Color32 = Color32::from_gray(42);
const OFF_BEAT: Color32 = Color32::from_gray(58);
const ON: Color32 = Color32::from_rgb(190, 110, 40);
const ACCENT: Color32 = Color32::from_rgb(255, 180, 70);
pub const PLAYHEAD: Color32 = Color32::from_rgb(120, 220, 160);
pub const BAR_LINE: Color32 = Color32::from_gray(150);

/// Keys of the hits whose cell (column = start step, row = drum) `area` touches.
pub fn hits_in_box(geom: &GridGeom, notes: &[Note], area: Rect) -> Vec<NoteKey> {
    notes
        .iter()
        .filter(|n| hit_cell(geom, n).is_some_and(|cell| cell.intersects(area)))
        .map(|n| (n.start, n.pitch))
        .collect()
}

/// Where a hit is drawn: the cell of the step it falls in.
fn hit_cell(geom: &GridGeom, note: &Note) -> Option<Rect> {
    let col = note.start / TICKS_PER_STEP;
    (col < geom.cols && (note.pitch as u32) < geom.rows).then(|| geom.cell_rect(col, note.pitch as u32).shrink(1.5))
}

/// What the grid did this frame.
pub struct DrumGridOutput {
    /// The (step, drum) clicked.
    pub clicked: Option<(u32, u8)>,
    /// A new selection (empty clears it).
    pub select: Option<Vec<NoteKey>>,
    /// The bar under the pointer, for Cmd+V.
    pub hovered_bar: Option<u32>,
}

/// Draws the grid and reports clicks, box selections and the bar under the pointer.
pub fn drum_grid(ui: &mut egui::Ui, pattern: &Pattern, loop_ticks: u32, playhead: Option<f64>, selected: &[NoteKey]) -> DrumGridOutput {
    let cols = loop_ticks / TICKS_PER_STEP;
    let rows = DRUM_KINDS.len() as u32;
    let (outer, response) = ui.allocate_exact_size(vec2(ui.available_width(), rows as f32 * ROW_H), Sense::click_and_drag());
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

    for note in pattern.notes().iter().filter(|n| selected.contains(&(n.start, n.pitch))) {
        if let Some(cell) = hit_cell(&geom, note) {
            painter.rect_stroke(cell, 3.0, Stroke::new(2.0, SELECTED_OUTLINE), StrokeKind::Inside);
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

    let mut out = DrumGridOutput {
        clicked: None,
        select: None,
        hovered_bar: response.hover_pos().filter(|p| geom.rect.contains(*p)).and_then(|p| geom.bar_at(p.x)),
    };

    // A drag starting anywhere draws a selection box.
    let box_id = response.id.with("box");
    if !(response.drag_started() || response.dragged() || response.drag_stopped()) {
        // Left over from a drag that ended elsewhere.
        ui.data_mut(|d| d.remove::<BoxDrag>(box_id));
    }
    if response.drag_started()
        && let Some(p) = ui.input(|i| i.pointer.press_origin())
    {
        let p = geom.rect.clamp(p);
        ui.data_mut(|d| d.insert_temp(box_id, BoxDrag { origin: p, current: p }));
    }
    if response.dragged()
        && let Some(pos) = response.interact_pointer_pos()
        && let Some(mut b) = ui.data(|d| d.get_temp::<BoxDrag>(box_id))
    {
        b.current = geom.rect.clamp(pos);
        ui.data_mut(|d| d.insert_temp(box_id, b));
    }
    if let Some(b) = ui.data(|d| d.get_temp::<BoxDrag>(box_id)) {
        let area = Rect::from_two_pos(b.origin, b.current);
        if response.drag_stopped() {
            out.select = Some(hits_in_box(&geom, pattern.notes(), area));
            ui.data_mut(|d| d.remove::<BoxDrag>(box_id));
        } else {
            painter.rect_filled(area, 2.0, BOX_FILL);
            painter.rect_stroke(area, 2.0, Stroke::new(1.0, BOX_EDGE), StrokeKind::Inside);
        }
    }

    if response.clicked()
        && let Some(cell) = response.interact_pointer_pos().and_then(|p| geom.cell_at(p))
    {
        if selected.is_empty() {
            out.clicked = Some((cell.0, cell.1 as u8));
        } else {
            // With something selected, a click just deselects.
            out.select = Some(Vec::new());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn box_selects_the_hits_whose_cells_it_touches() {
        let g = GridGeom { rect: Rect::from_min_max((0.0, 0.0).into(), (160.0, 80.0).into()), cols: 16, rows: 8 };
        let hit = |start, pitch| Note { start, len: 24, pitch, velocity: 0.8 };
        let notes = [hit(0, 0), hit(30, 2), hit(120, 7)]; // 30 is off the grid: drawn in step 1
        let area = Rect::from_min_max((5.0, 15.0).into(), (15.0, 25.0).into());
        assert_eq!(hits_in_box(&g, &notes, area), [(30, 2)]);
    }
}
