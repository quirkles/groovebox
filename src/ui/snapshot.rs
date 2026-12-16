//! Development aid: `GROOVEBOX_SNAPSHOT=/path/out.bmp groovebox` saves an image of the
//! window once it has settled, then quits. Lets the layout be checked without a person.
//! `GROOVEBOX_SNAPSHOT_TRACK=1..4` picks the selected track first, `GROOVEBOX_SNAPSHOT_PAGE=sound|env|lfo|insert|sends`
//! its page, and `GROOVEBOX_SNAPSHOT_OPEN=/path.groove` a project to open.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use eframe::egui::{self, ColorImage};

use super::pages::Page;

/// Frames to wait so fonts and layout have settled.
const SETTLE_FRAMES: u32 = 30;

pub struct Snapshot {
    path: PathBuf,
    frame: u32,
    done: Arc<AtomicBool>,
}

impl Snapshot {
    /// The track to select, from `GROOVEBOX_SNAPSHOT_TRACK` (1–4).
    pub fn track_from_env() -> Option<usize> {
        let n: usize = std::env::var("GROOVEBOX_SNAPSHOT_TRACK").ok()?.parse().ok()?;
        (1..=4).contains(&n).then(|| n - 1)
    }

    /// The page to show for that track, from `GROOVEBOX_SNAPSHOT_PAGE`.
    pub fn page_from_env() -> Option<Page> {
        Page::from_name(&std::env::var("GROOVEBOX_SNAPSHOT_PAGE").ok()?)
    }

    /// A project to open first, from `GROOVEBOX_SNAPSHOT_OPEN`.
    /// GROOVEBOX_SNAPSHOT_SELECT_BAR=n (1-based): show bar n selected, as clicking its number would.
    pub fn select_bar_from_env() -> Option<u32> {
        let n: u32 = std::env::var("GROOVEBOX_SNAPSHOT_SELECT_BAR").ok()?.parse().ok()?;
        n.checked_sub(1)
    }

    pub fn project_from_env() -> Option<PathBuf> {
        std::env::var_os("GROOVEBOX_SNAPSHOT_OPEN").map(PathBuf::from)
    }

    pub fn from_env() -> Option<Self> {
        let path = std::env::var_os("GROOVEBOX_SNAPSHOT")?;
        Some(Snapshot { path: path.into(), frame: 0, done: Arc::new(AtomicBool::new(false)) })
    }

    /// Call once per frame.
    pub fn tick(&mut self, ctx: &egui::Context) {
        self.frame += 1;
        if self.frame == SETTLE_FRAMES {
            let (path, done) = (self.path.clone(), self.done.clone());
            ctx.request_screenshot(move |image| {
                if let Err(err) = write_bmp(&path, &image) {
                    eprintln!("snapshot failed: {err}");
                }
                done.store(true, Ordering::Relaxed);
            });
        }
        if self.done.load(Ordering::Relaxed) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        ctx.request_repaint();
    }
}

/// A top-down 32-bit BMP: no compression, no row padding.
fn write_bmp(path: &Path, image: &ColorImage) -> std::io::Result<()> {
    let [w, h] = image.resolution();
    let data_len = (w * h * 4) as u32;
    let mut out = Vec::with_capacity(54 + data_len as usize);
    out.extend_from_slice(b"BM");
    out.extend_from_slice(&(54 + data_len).to_le_bytes());
    out.extend_from_slice(&[0; 4]);
    out.extend_from_slice(&54u32.to_le_bytes());
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&(w as i32).to_le_bytes());
    out.extend_from_slice(&(-(h as i32)).to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&32u16.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&data_len.to_le_bytes());
    out.extend_from_slice(&[0; 16]);
    for c in image.pixels() {
        out.extend_from_slice(&[c.b(), c.g(), c.r(), 255]);
    }
    std::fs::File::create(path)?.write_all(&out)
}
