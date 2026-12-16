//! Saving and opening projects as JSON files.

use std::path::Path;

use anyhow::Context;

use super::model::{PRESET_COUNTS, Pattern, Project, TrackId, TrackParams};

pub const FILE_EXTENSION: &str = "groove";

/// Writes pretty JSON next to `path` first, then renames it into place.
pub fn save(project: &Project, path: &Path) -> anyhow::Result<()> {
    let json = serde_json::to_string_pretty(project)?;
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    std::fs::write(&tmp, json).with_context(|| format!("writing {}", Path::new(&tmp).display()))?;
    std::fs::rename(&tmp, path).with_context(|| format!("replacing {}", path.display()))?;
    Ok(())
}

/// Reads a project and pulls any out-of-range values back into range.
pub fn load(path: &Path) -> anyhow::Result<Project> {
    let text = std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    let mut project: Project = serde_json::from_str(&text).context("not a Groovebox project")?;
    sanitize(&mut project);
    Ok(project)
}

/// `value` clamped to `lo..=hi`, or `fallback` if it isn't a number.
fn clamp(value: f32, lo: f32, hi: f32, fallback: f32) -> f32 {
    if value.is_finite() { value.clamp(lo, hi) } else { fallback }
}

pub fn sanitize(project: &mut Project) {
    let defaults = Project::default();
    project.tempo_bpm = clamp(project.tempo_bpm, 60.0, 200.0, defaults.tempo_bpm);
    project.swing = clamp(project.swing, 0.0, 1.0, 0.0);
    project.root = project.root.min(11);
    project.fx.feedback = clamp(project.fx.feedback, 0.0, 0.9, defaults.fx.feedback);
    project.fx.master = clamp(project.fx.master, 0.0, 1.0, defaults.fx.master);
    let loop_ticks = project.loop_ticks();
    for id in TrackId::ALL {
        let track = project.track_mut(id);
        if track.preset >= PRESET_COUNTS[id.index()] {
            track.preset = 0;
        }
        sanitize_params(&mut track.params);
        let max_pitch = if id == TrackId::Drums { 7 } else { 127 };
        let mut clean = Pattern::default();
        for &note in track.pattern.notes() {
            if note.pitch > max_pitch || note.start >= loop_ticks {
                continue;
            }
            let mut note = note;
            note.len = note.len.clamp(1, loop_ticks - note.start);
            note.velocity = clamp(note.velocity, 0.0, 1.0, 0.8);
            clean.insert(note);
        }
        track.pattern = clean;
    }
}

fn sanitize_params(p: &mut TrackParams) {
    let d = TrackParams::default();
    p.volume = clamp(p.volume, 0.0, 1.0, d.volume);
    p.filter = clamp(p.filter, -1.0, 1.0, d.filter);
    p.reverb = clamp(p.reverb, 0.0, 1.0, d.reverb);
    p.delay = clamp(p.delay, 0.0, 1.0, d.delay);
    p.attack = clamp(p.attack, 0.0, 1.0, d.attack);
    p.release = clamp(p.release, 0.0, 1.0, d.release);
    p.tune = clamp(p.tune, 0.0, 1.0, d.tune);
    p.decay = clamp(p.decay, 0.0, 1.0, d.decay);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::model::Note;

    fn temp() -> (tempfile::TempDir, std::path::PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.groove");
        (dir, path)
    }

    #[test]
    fn round_trip() {
        let (_dir, path) = temp();
        let mut p = Project::default();
        p.tempo_bpm = 93.0;
        save(&p, &path).unwrap();
        assert_eq!(load(&path).unwrap(), p);
    }

    #[test]
    fn corrupt_file_is_an_error() {
        let (_dir, path) = temp();
        std::fs::write(&path, "not json").unwrap();
        assert!(load(&path).is_err());
    }

    #[test]
    fn missing_file_is_an_error() {
        let (dir, _path) = temp();
        assert!(load(&dir.path().join("nope.groove")).is_err());
    }

    #[test]
    fn missing_fields_use_defaults() {
        let (_dir, path) = temp();
        std::fs::write(&path, r#"{"version":1,"tempo_bpm":95.0}"#).unwrap();
        let p = load(&path).unwrap();
        assert_eq!(p.tempo_bpm, 95.0);
        assert_eq!(p.tracks, Project::default().tracks);
    }

    #[test]
    fn out_of_range_values_are_sanitized() {
        let (_dir, path) = temp();
        let mut v = serde_json::to_value(Project::default()).unwrap();
        v["tempo_bpm"] = 999.0.into();
        v["tracks"][0]["preset"] = 42.into();
        v["tracks"][3]["pattern"]["notes"] = serde_json::json!([
            {"start": 0, "len": 24, "pitch": 12, "velocity": 0.8},
            {"start": 5000, "len": 24, "pitch": 0, "velocity": 0.8},
            {"start": 24, "len": 24, "pitch": 1, "velocity": 3.0}
        ]);
        std::fs::write(&path, v.to_string()).unwrap();
        let p = load(&path).unwrap();
        assert_eq!((p.tempo_bpm, p.tracks[0].preset), (200.0, 0));
        assert_eq!(
            p.track(TrackId::Drums).pattern.notes(),
            &[Note { start: 24, len: 24, pitch: 1, velocity: 1.0 }]
        );
    }

    #[test]
    fn save_leaves_no_temp_file() {
        let (dir, path) = temp();
        save(&Project::default(), &path).unwrap();
        let names: Vec<_> = std::fs::read_dir(dir.path()).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(names, ["a.groove"]);
    }

    #[test]
    fn missing_nested_fields_fall_back_to_defaults() {
        let mut v = serde_json::to_value(Project::default()).unwrap();
        v["tracks"][1]["params"].as_object_mut().unwrap().remove("tune");
        v["tracks"][2].as_object_mut().unwrap().remove("preset");
        v["tracks"][3]["pattern"].as_object_mut().unwrap().remove("notes");
        v["fx"].as_object_mut().unwrap().remove("master");
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("old.groove");
        std::fs::write(&path, v.to_string()).unwrap();
        let p = load(&path).unwrap();
        assert_eq!(p.tracks[1].params.tune, 0.5);
        assert_eq!(p.tracks[2].preset, 0);
        assert!(p.tracks[3].pattern.notes().is_empty());
        assert_eq!(p.fx.master, 0.8);
    }
}
