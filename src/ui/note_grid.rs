//! The note grid for synth tracks: three octaves of rows, one column per 1/16 step.
//! Click to add, right-click or Cmd-click to delete, drag to move, drag the right edge to resize.
//! Drag from an empty spot to box-select; drag a selected note to move the whole selection.

use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, StrokeKind, pos2, vec2};

use super::drum_grid::{BAR_LINE, PLAYHEAD};
use super::grid_geom::GridGeom;
use super::transport::NOTE_NAMES;
use crate::music::scale::{Scale, in_scale};
use crate::music::timing::{TICKS_PER_BAR, TICKS_PER_QUARTER, TICKS_PER_STEP};
use crate::project::selection::NoteKey;
use crate::project::{Note, Pattern};

/// The last few pixels of a note grab its length instead of the note.
const EDGE_PX: f32 = 6.0;
const ROWS: u32 = 36;
pub const LABEL_W: f32 = 44.0;
const MIN_ROW_H: f32 = 12.0;

const ROW_WHITE: Color32 = Color32::from_gray(40);
const ROW_BLACK: Color32 = Color32::from_gray(30);
const ROW_IN_KEY: Color32 = Color32::from_rgb(48, 52, 62);
const ROOT_MARK: Color32 = Color32::from_rgb(90, 140, 220);
const NOTE: Color32 = Color32::from_rgb(230, 150, 60);
const NOTE_OUT_OF_KEY: Color32 = Color32::from_rgb(220, 70, 70);
pub const SELECTED_OUTLINE: Color32 = Color32::WHITE;
pub const BOX_FILL: Color32 = Color32::from_rgba_premultiplied(30, 45, 70, 60);
pub const BOX_EDGE: Color32 = Color32::from_rgb(120, 170, 255);

/// What the grid did this frame.
pub struct NoteGridOutput {
    pub edits: Vec<NoteEdit>,
    /// A new selection (empty clears it).
    pub select: Option<Vec<NoteKey>>,
    /// The bar under the pointer, for Cmd+V.
    pub hovered_bar: Option<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum NoteHit {
    Body(usize),
    RightEdge(usize),
    Empty { step: u32, pitch: u8 },
}

/// Edits the grid asks for. Notes are named by (start, pitch), which the pattern keeps unique.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum NoteEdit {
    Add { start: u32, pitch: u8 },
    Delete { start: u32, pitch: u8 },
    /// A drag is about to change something: one undo step for the whole gesture.
    BeginDrag,
    Move { from: (u32, u8), to: (u32, u8) },
    Resize { at: (u32, u8), len: u32 },
    /// Dragging the selection starts: one undo step for the whole gesture.
    BeginSelectionDrag,
    /// How far the selection has been dragged, measured from where the drag began.
    MoveSelection { d_steps: i32, d_pitch: i32 },
    EndSelectionDrag,
}

/// What's under `pos`. Row 0 is `top_pitch`; each row down is a semitone lower.
pub fn hit_test(geom: &GridGeom, top_pitch: u8, notes: &[Note], pos: Pos2) -> Option<NoteHit> {
    let (col, row) = geom.cell_at(pos)?;
    let pitch = top_pitch.checked_sub(row as u8)?;
    // Later notes are drawn on top, so they win.
    for (i, note) in notes.iter().enumerate().rev() {
        if note.pitch != pitch {
            continue;
        }
        let (x0, x1) = (geom.x_for_tick(note.start as f64), geom.x_for_tick((note.start + note.len) as f64));
        if pos.x >= x0 && pos.x < x1 {
            return Some(if pos.x >= x1 - EDGE_PX { NoteHit::RightEdge(i) } else { NoteHit::Body(i) });
        }
    }
    Some(NoteHit::Empty { step: col, pitch })
}

/// Keys of the notes whose drawn rectangle `area` touches. Notes outside the visible rows never count.
pub fn notes_in_box(geom: &GridGeom, top_pitch: u8, notes: &[Note], area: Rect) -> Vec<NoteKey> {
    notes
        .iter()
        .filter(|n| n.pitch <= top_pitch && ((top_pitch - n.pitch) as u32) < geom.rows)
        .filter(|n| note_rect(geom, top_pitch, n).intersects(area))
        .map(|n| (n.start, n.pitch))
        .collect()
}

/// Where a visible note is drawn.
fn note_rect(geom: &GridGeom, top_pitch: u8, note: &Note) -> Rect {
    let row = geom.cell_rect(0, (top_pitch - note.pitch) as u32);
    let x0 = geom.x_for_tick(note.start as f64);
    let x1 = geom.x_for_tick((note.start + note.len) as f64);
    Rect::from_min_max(pos2(x0 + 1.0, row.min.y + 1.0), pos2(x1 - 1.0, row.max.y - 1.0))
}

/// A box selection being dragged out, kept in egui's temp memory between frames.
#[derive(Clone, Copy, Debug)]
pub struct BoxDrag {
    pub origin: Pos2,
    pub current: Pos2,
}

/// The selection being dragged: the cell it was grabbed in and the last offset sent.
#[derive(Clone, Copy, Debug)]
struct GroupDrag {
    grab: (i32, i32),
    last: (i32, i32),
    begun: bool,
}

/// A drag in progress, kept in egui's temp memory between frames.
#[derive(Clone, Copy, Debug)]
struct Drag {
    /// The note's current (start, pitch).
    key: (u32, u8),
    len: u32,
    mode: DragMode,
    /// Whether BeginDrag has been sent; it waits for the first real change.
    begun: bool,
}

#[derive(Clone, Copy, Debug)]
enum DragMode {
    /// How many steps right of the note's start it was grabbed.
    Move { grab_steps: i32 },
    Resize,
}

#[allow(clippy::too_many_arguments)]
pub fn note_grid(
    ui: &mut egui::Ui,
    pattern: &Pattern,
    loop_ticks: u32,
    root: u8,
    scale: Scale,
    octave: i8,
    playhead: Option<f64>,
    selected: &[NoteKey],
) -> NoteGridOutput {
    let notes = pattern.notes();
    let low = 12 * octave.clamp(0, 7) as u8;
    let top_pitch = low + (ROWS - 1) as u8;
    let cols = loop_ticks / TICKS_PER_STEP;
    let size = vec2(ui.available_width(), ui.available_height().max(ROWS as f32 * MIN_ROW_H));
    let (outer, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
    let geom = GridGeom { rect: Rect::from_min_max(pos2(outer.min.x + LABEL_W, outer.min.y), outer.max), cols, rows: ROWS };
    let painter = ui.painter_at(outer);
    let scaled = scale != Scale::Chromatic;
    let out_of_key = |pitch: u8| scaled && !in_scale(pitch, root, scale);

    // Rows, with note names down the left.
    let text = ui.visuals().weak_text_color();
    for row in 0..ROWS {
        let pitch = top_pitch - row as u8;
        let r = geom.cell_rect(0, row);
        let row_rect = Rect::from_min_max(pos2(geom.rect.min.x, r.min.y), pos2(geom.rect.max.x, r.max.y));
        let black = matches!(pitch % 12, 1 | 3 | 6 | 8 | 10);
        let fill = if scaled && !out_of_key(pitch) {
            ROW_IN_KEY
        } else if black {
            ROW_BLACK
        } else {
            ROW_WHITE
        };
        painter.rect_filled(row_rect.shrink2(vec2(0.0, 0.5)), 0.0, fill);
        let is_root = pitch % 12 == root % 12;
        if is_root {
            painter.rect_filled(Rect::from_min_size(row_rect.min, vec2(3.0, row_rect.height())), 0.0, ROOT_MARK);
        }
        let name = format!("{}{}", NOTE_NAMES[(pitch % 12) as usize], pitch as i32 / 12 - 1);
        let color = if is_root { ROOT_MARK } else { text };
        painter.text(pos2(outer.min.x + 4.0, r.center().y), Align2::LEFT_CENTER, name, FontId::proportional(11.0), color);
    }

    // Lines: faint per step, stronger per beat, strongest per bar.
    for col in 0..=cols {
        let tick = col * TICKS_PER_STEP;
        let x = geom.x_for_tick(tick as f64);
        let stroke = if tick % TICKS_PER_BAR == 0 {
            Stroke::new(2.0, BAR_LINE)
        } else if tick % TICKS_PER_QUARTER == 0 {
            Stroke::new(1.0, Color32::from_gray(80))
        } else {
            Stroke::new(1.0, Color32::from_gray(50))
        };
        painter.line_segment([pos2(x, geom.rect.min.y), pos2(x, geom.rect.max.y)], stroke);
    }

    // Notes, and a hint about any outside the three visible octaves.
    let (mut above, mut below) = (0, 0);
    for note in notes {
        if note.pitch > top_pitch {
            above += 1;
            continue;
        }
        if note.pitch < low {
            below += 1;
            continue;
        }
        let rect = note_rect(&geom, top_pitch, note);
        let color = if out_of_key(note.pitch) { NOTE_OUT_OF_KEY } else { NOTE };
        painter.rect_filled(rect, 3.0, color);
        let edge = Rect::from_min_max(pos2((rect.max.x + 1.0 - EDGE_PX).max(rect.min.x), rect.min.y), rect.max);
        painter.rect_filled(edge, 3.0, color.gamma_multiply(0.7));
        if selected.contains(&(note.start, note.pitch)) {
            painter.rect_stroke(rect, 3.0, Stroke::new(2.0, SELECTED_OUTLINE), StrokeKind::Inside);
        }
    }
    let hint = |n: usize, dir: &str| format!("{n} note{} {dir} — change octave with Z / X", if n == 1 { "" } else { "s" });
    if above > 0 {
        painter.text(geom.rect.right_top() + vec2(-6.0, 4.0), Align2::RIGHT_TOP, hint(above, "above"), FontId::proportional(12.0), NOTE);
    }
    if below > 0 {
        painter.text(geom.rect.right_bottom() + vec2(-6.0, -4.0), Align2::RIGHT_BOTTOM, hint(below, "below"), FontId::proportional(12.0), NOTE);
    }

    if let Some(tick) = playhead.filter(|t| *t >= 0.0) {
        let x = geom.x_for_tick(tick % loop_ticks as f64);
        painter.line_segment([pos2(x, geom.rect.min.y), pos2(x, geom.rect.max.y)], Stroke::new(2.0, PLAYHEAD));
    }

    let mut out = NoteGridOutput {
        edits: Vec::new(),
        select: None,
        hovered_bar: response.hover_pos().filter(|p| geom.rect.contains(*p)).and_then(|p| geom.bar_at(p.x)),
    };
    handle_pointer(ui, &response, &geom, top_pitch, notes, loop_ticks, selected, &mut out);
    if let Some(b) = ui.data(|d| d.get_temp::<BoxDrag>(response.id.with("box"))) {
        let area = Rect::from_two_pos(b.origin, b.current);
        painter.rect_filled(area, 2.0, BOX_FILL);
        painter.rect_stroke(area, 2.0, Stroke::new(1.0, BOX_EDGE), StrokeKind::Inside);
    }
    out
}

/// The (column, row) under `pos`, held inside the grid.
fn cell_clamped(geom: &GridGeom, pos: Pos2) -> (i32, i32) {
    let (col, row) = geom.cell_at(geom.rect.clamp(pos)).unwrap_or((0, 0));
    (col as i32, row as i32)
}

#[allow(clippy::too_many_arguments)]
fn handle_pointer(
    ui: &egui::Ui,
    response: &egui::Response,
    geom: &GridGeom,
    top_pitch: u8,
    notes: &[Note],
    loop_ticks: u32,
    selected: &[NoteKey],
    out: &mut NoteGridOutput,
) {
    let drag_id = response.id.with("drag");
    let box_id = response.id.with("box");
    let group_id = response.id.with("group");
    let command = ui.input(|i| i.modifiers.command);
    let is_selected = |i: usize| selected.contains(&(notes[i].start, notes[i].pitch));

    // A drag that ended somewhere this grid never heard about (say the track changed mid-drag)
    // must not linger and steer the next one.
    let dragging = response.drag_started() || response.dragged() || response.drag_stopped();
    if !dragging || response.drag_started() {
        ui.data_mut(|d| {
            d.remove::<BoxDrag>(box_id);
            d.remove::<GroupDrag>(group_id);
        });
    }

    if response.drag_started() {
        let origin = ui.input(|i| i.pointer.press_origin());
        let hit = origin.and_then(|p| hit_test(geom, top_pitch, notes, p).map(|h| (p, h)));
        match hit {
            Some((p, NoteHit::Body(i))) if is_selected(i) => {
                let grab = cell_clamped(geom, p);
                ui.data_mut(|d| d.insert_temp(group_id, GroupDrag { grab, last: (0, 0), begun: false }));
            }
            Some((p, NoteHit::Empty { .. })) => {
                ui.data_mut(|d| d.insert_temp(box_id, BoxDrag { origin: p, current: p }));
            }
            Some((_, NoteHit::Body(i) | NoteHit::RightEdge(i))) if !is_selected(i) && !selected.is_empty() => {
                // Grabbing a note outside the selection works on that note alone.
                out.select = Some(Vec::new());
            }
            _ => {}
        }
        let drag = match hit {
            Some((_, NoteHit::Body(i))) if is_selected(i) => None,
            Some((p, NoteHit::Body(i))) => {
                let n = notes[i];
                let grab_steps = geom.cell_at(p).map_or(0, |(col, _)| col as i32 - (n.start / TICKS_PER_STEP) as i32);
                Some(Drag { key: (n.start, n.pitch), len: n.len, mode: DragMode::Move { grab_steps }, begun: false })
            }
            Some((_, NoteHit::RightEdge(i))) => {
                let n = notes[i];
                Some(Drag { key: (n.start, n.pitch), len: n.len, mode: DragMode::Resize, begun: false })
            }
            _ => None,
        };
        ui.data_mut(|d| match drag {
            Some(drag) => {
                d.insert_temp(drag_id, drag);
            }
            None => d.remove::<Drag>(drag_id),
        });
    }

    if response.dragged()
        && let Some(mut drag) = ui.data(|d| d.get_temp::<Drag>(drag_id))
        && let Some(pos) = response.interact_pointer_pos()
    {
        let pos = geom.rect.clamp(pos);
        let edit = match drag.mode {
            DragMode::Move { grab_steps } => geom.cell_at(pos).and_then(|(col, row)| {
                let step = (col as i32 - grab_steps).max(0) as u32;
                // Keep the whole note inside the loop.
                let start = (step * TICKS_PER_STEP).min(loop_ticks.saturating_sub(drag.len));
                let to = (start, top_pitch - row as u8);
                (to != drag.key).then(|| {
                    let edit = NoteEdit::Move { from: drag.key, to };
                    drag.key = to;
                    edit
                })
            }),
            DragMode::Resize => {
                let tick = (pos.x - geom.rect.min.x) / geom.rect.width() * loop_ticks as f32;
                let steps = ((tick - drag.key.0 as f32) / TICKS_PER_STEP as f32).round().max(1.0) as u32;
                let len = (steps * TICKS_PER_STEP).min(loop_ticks - drag.key.0);
                (len != drag.len).then(|| {
                    drag.len = len;
                    NoteEdit::Resize { at: drag.key, len }
                })
            }
        };
        if let Some(edit) = edit {
            if !drag.begun {
                out.edits.push(NoteEdit::BeginDrag);
                drag.begun = true;
            }
            out.edits.push(edit);
        }
        ui.data_mut(|d| d.insert_temp(drag_id, drag));
    }

    if response.dragged()
        && let Some(pos) = response.interact_pointer_pos()
    {
        if let Some(mut b) = ui.data(|d| d.get_temp::<BoxDrag>(box_id)) {
            b.current = geom.rect.clamp(pos);
            ui.data_mut(|d| d.insert_temp(box_id, b));
        }
        if let Some(mut g) = ui.data(|d| d.get_temp::<GroupDrag>(group_id)) {
            let (col, row) = cell_clamped(geom, pos);
            // Rows run downwards from the top pitch, so moving down lowers the pitch.
            let offset = (col - g.grab.0, g.grab.1 - row);
            if offset != g.last {
                if !g.begun {
                    out.edits.push(NoteEdit::BeginSelectionDrag);
                    g.begun = true;
                }
                out.edits.push(NoteEdit::MoveSelection { d_steps: offset.0, d_pitch: offset.1 });
                g.last = offset;
            }
            ui.data_mut(|d| d.insert_temp(group_id, g));
        }
    }

    if response.drag_stopped() {
        ui.data_mut(|d| d.remove::<Drag>(drag_id));
        if let Some(b) = ui.data(|d| d.get_temp::<BoxDrag>(box_id)) {
            out.select = Some(notes_in_box(geom, top_pitch, notes, Rect::from_two_pos(b.origin, b.current)));
            ui.data_mut(|d| d.remove::<BoxDrag>(box_id));
        }
        if let Some(g) = ui.data(|d| d.get_temp::<GroupDrag>(group_id)) {
            if g.begun {
                out.edits.push(NoteEdit::EndSelectionDrag);
            }
            ui.data_mut(|d| d.remove::<GroupDrag>(group_id));
        }
    }

    let delete_at = |p: Pos2| match hit_test(geom, top_pitch, notes, p) {
        Some(NoteHit::Body(i) | NoteHit::RightEdge(i)) => Some(NoteEdit::Delete { start: notes[i].start, pitch: notes[i].pitch }),
        _ => None,
    };
    if response.clicked()
        && let Some(p) = response.interact_pointer_pos()
    {
        let edit = if command {
            delete_at(p)
        } else {
            match hit_test(geom, top_pitch, notes, p) {
                // With something selected, a click on an empty spot just deselects.
                Some(NoteHit::Empty { .. }) if !selected.is_empty() => {
                    out.select = Some(Vec::new());
                    None
                }
                Some(NoteHit::Empty { step, pitch }) => Some(NoteEdit::Add { start: step * TICKS_PER_STEP, pitch }),
                _ => None,
            }
        };
        out.edits.extend(edit);
    }
    if response.secondary_clicked()
        && let Some(p) = response.interact_pointer_pos()
    {
        out.edits.extend(delete_at(p));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hit_test_finds_body_edge_and_empty() {
        let g = GridGeom { rect: egui::Rect::from_min_max((0.0, 0.0).into(), (320.0, 360.0).into()), cols: 32, rows: 36 };
        let notes = [Note { start: 48, len: 48, pitch: 83, velocity: 0.8 }];
        assert_eq!(hit_test(&g, 83, &notes, (25.0, 5.0).into()), Some(NoteHit::Body(0)));
        assert_eq!(hit_test(&g, 83, &notes, (37.0, 5.0).into()), Some(NoteHit::RightEdge(0)));
        assert_eq!(hit_test(&g, 83, &notes, (5.0, 15.0).into()), Some(NoteHit::Empty { step: 0, pitch: 82 }));
        assert_eq!(hit_test(&g, 83, &notes, (400.0, 5.0).into()), None);
    }

    #[test]
    fn box_selects_notes_it_touches_and_ignores_off_screen_ones() {
        let g = GridGeom { rect: egui::Rect::from_min_max((0.0, 0.0).into(), (320.0, 360.0).into()), cols: 32, rows: 36 };
        let notes = [
            Note { start: 48, len: 48, pitch: 83, velocity: 0.8 },  // x 20–40, row 0
            Note { start: 240, len: 24, pitch: 80, velocity: 0.8 }, // x 100–110, row 3
            Note { start: 0, len: 24, pitch: 90, velocity: 0.8 },   // above the visible rows
            Note { start: 0, len: 24, pitch: 40, velocity: 0.8 },   // below them
        ];
        let small = egui::Rect::from_min_max((15.0, 0.0).into(), (25.0, 5.0).into());
        assert_eq!(notes_in_box(&g, 83, &notes, small), [(48, 83)]);
        assert_eq!(notes_in_box(&g, 83, &notes, g.rect), [(48, 83), (240, 80)]);
    }
}
