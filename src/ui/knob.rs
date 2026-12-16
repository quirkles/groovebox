//! A rotary knob: drag up or down to turn it, double-click to reset.

use std::f32::consts::PI;

use eframe::egui::{self, Color32, Sense, Stroke, Vec2};

/// Dragging this many pixels sweeps the whole range.
const FULL_SWEEP_PX: f32 = 200.0;
const SIZE: f32 = 40.0;
/// The knob turns through 270°, from bottom-left to bottom-right.
const ARC: f32 = 1.5 * PI;

/// The new value after dragging `delta_y` pixels (negative is up).
pub fn drag_value(value: f32, delta_y: f32, min: f32, max: f32) -> f32 {
    (value - delta_y * (max - min) / FULL_SWEEP_PX).clamp(min, max)
}

pub fn knob(ui: &mut egui::Ui, value: &mut f32, min: f32, max: f32, default: f32, label: &str) -> egui::Response {
    // A fixed cell, so a row of knobs packs tightly whatever surrounds it.
    let cell = Vec2::new(SIZE + 22.0, SIZE + 34.0);
    ui.allocate_ui_with_layout(cell, egui::Layout::top_down(egui::Align::Center), |ui| {
        ui.set_min_size(cell);
        let (rect, mut response) = ui.allocate_exact_size(Vec2::splat(SIZE), Sense::click_and_drag());
        if response.double_clicked() {
            *value = default;
            response.mark_changed();
        } else if response.dragged() {
            let new = drag_value(*value, response.drag_delta().y, min, max);
            if new != *value {
                *value = new;
                response.mark_changed();
            }
        }

        let painter = ui.painter_at(rect.expand(2.0));
        let visuals = ui.style().interact(&response);
        let center = rect.center();
        let radius = SIZE * 0.5 - 2.0;
        painter.circle(center, radius, visuals.bg_fill, visuals.bg_stroke);
        let frac = ((*value - min) / (max - min)).clamp(0.0, 1.0);
        // 0 points at bottom-left; angles run clockwise on screen.
        let angle = 0.75 * PI + frac * ARC;
        let tip = center + Vec2::angled(angle) * (radius - 3.0);
        painter.line_segment([center, tip], Stroke::new(3.0, Color32::from_rgb(240, 170, 60)));

        ui.label(egui::RichText::new(label).small());
        ui.label(egui::RichText::new(format_value(*value, min, max)).small().weak());
        response.on_hover_text("Drag up or down. Double-click to reset.")
    })
    .inner
}

fn format_value(value: f32, min: f32, max: f32) -> String {
    if max - min >= 10.0 { format!("{value:.0}") } else { format!("{value:.2}") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drag_up_increases_and_clamps() {
        assert_eq!(drag_value(0.5, -50.0, 0.0, 1.0), 0.75);
        assert_eq!(drag_value(0.5, -100.0, 0.0, 1.0), 1.0);
        assert_eq!(drag_value(0.0, 40.0, -1.0, 1.0), -0.4);
        assert_eq!(drag_value(0.9, -500.0, 0.0, 1.0), 1.0);
    }

    #[test]
    fn drag_covers_wide_ranges_too() {
        assert_eq!(drag_value(110.0, -100.0, 60.0, 200.0), 180.0);
        assert_eq!(drag_value(110.0, 1_000.0, 60.0, 200.0), 60.0);
    }
}
