//! Maps between grid cells, ticks and screen positions. Shared by the drum and note grids.

use eframe::egui::{Pos2, Rect};

use crate::music::timing::{STEPS_PER_BAR, TICKS_PER_STEP};

#[derive(Clone, Copy, Debug)]
pub struct GridGeom {
    pub rect: Rect,
    pub cols: u32,
    pub rows: u32,
}

impl GridGeom {
    fn cell_w(&self) -> f32 {
        self.rect.width() / self.cols as f32
    }

    fn cell_h(&self) -> f32 {
        self.rect.height() / self.rows as f32
    }

    /// (col, row) under `pos`, or None outside the grid.
    pub fn cell_at(&self, pos: Pos2) -> Option<(u32, u32)> {
        if !self.rect.contains(pos) {
            return None;
        }
        let col = ((pos.x - self.rect.min.x) / self.cell_w()) as u32;
        let row = ((pos.y - self.rect.min.y) / self.cell_h()) as u32;
        // The far edges count as inside the rect; keep them in the last cell.
        Some((col.min(self.cols - 1), row.min(self.rows - 1)))
    }

    pub fn cell_rect(&self, col: u32, row: u32) -> Rect {
        let min = self.rect.min + egui_vec(col as f32 * self.cell_w(), row as f32 * self.cell_h());
        Rect::from_min_size(min, egui_vec(self.cell_w(), self.cell_h()))
    }

    /// The bar (16 columns) under `x`, or None outside the grid's width.
    pub fn bar_at(&self, x: f32) -> Option<u32> {
        if x < self.rect.min.x || x > self.rect.max.x {
            return None;
        }
        let col = (((x - self.rect.min.x) / self.cell_w()) as u32).min(self.cols - 1);
        Some(col / STEPS_PER_BAR)
    }

    /// One column per step.
    pub fn x_for_tick(&self, tick: f64) -> f32 {
        self.rect.min.x + (tick / TICKS_PER_STEP as f64) as f32 * self.cell_w()
    }
}

fn egui_vec(x: f32, y: f32) -> eframe::egui::Vec2 {
    eframe::egui::vec2(x, y)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn g() -> GridGeom {
        GridGeom { rect: Rect::from_min_max((0.0, 0.0).into(), (160.0, 80.0).into()), cols: 16, rows: 8 }
    }

    #[test]
    fn cell_at_maps_corners() {
        let g = g();
        assert_eq!(g.cell_at((0.5, 0.5).into()), Some((0, 0)));
        assert_eq!(g.cell_at((159.5, 79.5).into()), Some((15, 7)));
        assert_eq!(g.cell_at((160.5, 10.0).into()), None);
        assert_eq!(g.cell_at((-1.0, 10.0).into()), None);
    }

    #[test]
    fn x_for_tick_uses_steps() {
        let g = g();
        assert_eq!(g.x_for_tick(0.0), 0.0);
        assert_eq!(g.x_for_tick(24.0), 10.0);
    }

    #[test]
    fn cell_rect_round_trips() {
        let g = g();
        assert_eq!(g.cell_at(g.cell_rect(3, 5).center()), Some((3, 5)));
    }

    #[test]
    fn bar_at_maps_x_to_bars() {
        let g = GridGeom { rect: Rect::from_min_max((0.0, 0.0).into(), (320.0, 80.0).into()), cols: 32, rows: 8 };
        assert_eq!(g.bar_at(5.0), Some(0));
        assert_eq!(g.bar_at(165.0), Some(1));
        assert_eq!(g.bar_at(400.0), None);
        assert_eq!(g.bar_at(-1.0), None);
    }
}
