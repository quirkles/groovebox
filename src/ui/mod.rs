mod app;
mod bar_strip;
mod drum_grid;
mod grid_geom;
mod knob;
mod note_grid;
mod pages;
mod snapshot;
mod tracks;
mod transport;

pub use app::GrooveboxApp;
pub use note_grid::NoteEdit;

/// The key shortcuts are held with: Cmd on a Mac, Ctrl elsewhere (egui maps them the same way).
pub(crate) const COMMAND_KEY: &str = if cfg!(target_os = "macos") { "Cmd" } else { "Ctrl" };

/// The window's options. `snapshot` opens it without taking keyboard focus.
pub fn native_options(snapshot: bool) -> eframe::NativeOptions {
    let mut viewport = eframe::egui::ViewportBuilder::default().with_inner_size([1200.0, 760.0]).with_title("Groovebox");
    if snapshot {
        // A snapshot run must not take keyboard focus from whatever the person is doing.
        viewport = viewport.with_active(false);
    }
    // Cmd+C/X/V come through as ordinary key presses. Otherwise egui turns them into clipboard
    // events, and sends nothing at all for Cmd+V when the Mac's own clipboard is empty.
    let mut options = eframe::NativeOptions { viewport, clipboard_shortcuts: false, ..Default::default() };
    // Without vsync a key press starts a frame straight away instead of waiting up to a
    // whole display frame (~17 ms) before the app even sees it.
    options.wgpu_options.surface =
        eframe::SurfaceConfig { present_mode: eframe::wgpu::PresentMode::AutoNoVsync, ..eframe::SurfaceConfig::LOW_LATENCY };
    options
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copy_and_paste_keys_reach_the_app() {
        assert!(!native_options(false).clipboard_shortcuts);
    }
}
