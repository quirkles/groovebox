//! The strip of bar numbers above each grid: click a number to select that whole bar,
//! Shift-click to add or remove more. While something is copied, the bar under the pointer
//! lights up to show where Cmd+V will paste.

use eframe::egui::{self, Align2, Color32, FontId, Rect, Sense, pos2, vec2};

use super::grid_geom::GridGeom;
use crate::music::timing::{STEPS_PER_BAR, TICKS_PER_BAR};

const STRIP_H: f32 = 18.0;
const FILL: Color32 = Color32::from_gray(36);
const HOVER: Color32 = Color32::from_gray(50);
const PASTE_TARGET: Color32 = Color32::from_rgb(52, 70, 96);
pub const SELECTED: Color32 = Color32::from_rgb(70, 110, 170);

pub struct BarStripOutput {
    /// The bar clicked, and whether Shift was held.
    pub clicked: Option<(u32, bool)>,
    pub hovered_bar: Option<u32>,
}

/// `label_w` is the width of the grid's label column below, so the bars line up with its columns.
/// How a bar in the strip is filled. `paste_target` is the bar Cmd+V would paste into, if anything is copied.
fn bar_fill(bar: u32, selected_bars: &[u32], hovered: Option<u32>, paste_target: Option<u32>) -> Color32 {
    if selected_bars.contains(&bar) {
        SELECTED
    } else if paste_target == Some(bar) {
        PASTE_TARGET
    } else if hovered == Some(bar) {
        HOVER
    } else {
        FILL
    }
}

pub fn bar_strip(ui: &mut egui::Ui, label_w: f32, cols: u32, selected_bars: &[u32], paste_target: Option<u32>) -> BarStripOutput {
    let (outer, response) = ui.allocate_exact_size(vec2(ui.available_width(), STRIP_H), Sense::click());
    let geom = GridGeom { rect: Rect::from_min_max(pos2(outer.min.x + label_w, outer.min.y), outer.max), cols, rows: 1 };
    let painter = ui.painter_at(outer);
    let hovered_bar = response.hover_pos().and_then(|p| geom.bar_at(p.x));
    let text = ui.visuals().text_color();
    for bar in 0..cols / STEPS_PER_BAR {
        let x0 = geom.x_for_tick((bar * TICKS_PER_BAR) as f64);
        let x1 = geom.x_for_tick(((bar + 1) * TICKS_PER_BAR) as f64);
        let rect = Rect::from_min_max(pos2(x0 + 1.0, outer.min.y + 1.0), pos2(x1 - 1.0, outer.max.y - 1.0));
        painter.rect_filled(rect, 3.0, bar_fill(bar, selected_bars, hovered_bar, paste_target));
        painter.text(pos2(x0 + 6.0, rect.center().y), Align2::LEFT_CENTER, (bar + 1).to_string(), FontId::proportional(12.0), text);
    }
    let shift = ui.input(|i| i.modifiers.shift);
    let clicked = response.clicked().then(|| response.interact_pointer_pos()).flatten().and_then(|p| geom.bar_at(p.x)).map(|bar| (bar, shift));
    response.on_hover_text("Click a bar to select it. Shift-click to add more.");
    BarStripOutput { clicked, hovered_bar }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_paste_target_lights_up_wherever_the_pointer_is() {
        assert_eq!(bar_fill(1, &[], None, Some(1)), PASTE_TARGET); // pointer over the grid, not the strip
        assert_eq!(bar_fill(0, &[], None, Some(1)), FILL);
        assert_eq!(bar_fill(1, &[1], None, Some(1)), SELECTED);
        assert_eq!(bar_fill(0, &[], Some(0), None), HOVER);
    }
}
