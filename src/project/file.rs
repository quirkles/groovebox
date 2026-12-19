//! Saving and opening projects as JSON files.

use std::path::Path;

use anyhow::Context;

use super::model::{KIT_COUNT, Pattern, Project, TrackId, TrackParams};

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

/// Each synth track's sounds, in the order files saved before sounds had names number them.
const LEGACY_SOUNDS: [&[&str]; 3] = [
    &["Warm Pad", "E-Piano", "Pluck", "Organ", "Strings"],
    &["Saw Lead", "Square Lead", "Soft Sine", "Acid Lead"],
    &["Sub Bass", "Acid Bass", "Pluck Bass", "FM Bass"],
];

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
        if let Some(legacy) = LEGACY_SOUNDS.get(id.index()) {
            // Synth track: an old file names its sound by number in the track's own list.
            if track.sound.is_empty() {
                track.sound = legacy.get(track.preset).unwrap_or(&legacy[0]).to_string();
            }
            track.preset = 0;
        } else if track.preset >= KIT_COUNT {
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
    for (value, default) in [
        (&mut p.cutoff, d.cutoff),
        (&mut p.resonance, d.resonance),
        (&mut p.sustain, d.sustain),
        (&mut p.lfo_rate, d.lfo_rate),
        (&mut p.lfo_pitch, d.lfo_pitch),
        (&mut p.lfo_filter, d.lfo_filter),
        (&mut p.lfo_volume, d.lfo_volume),
        (&mut p.lfo_shape, d.lfo_shape),
        (&mut p.insert_mix, d.insert_mix),
        (&mut p.chorus, d.chorus),
    ] {
        *value = clamp(*value, 0.0, 1.0, default);
    }
    p.env_filter = clamp(p.env_filter, -1.0, 1.0, d.env_filter);
    p.env_pitch = clamp(p.env_pitch, -1.0, 1.0, d.env_pitch);
    p.pan = clamp(p.pan, -1.0, 1.0, d.pan);
    p.env_shape = clamp(p.env_shape, -1.0, 1.0, d.env_shape);
    for (k, default) in p.engine.iter_mut().zip(d.engine) {
        *k = clamp(*k, 0.0, 1.0, default);
    }
    for (knobs, defaults) in p.insert_knobs.iter_mut().zip(d.insert_knobs) {
        for (k, default) in knobs.iter_mut().zip(defaults) {
            *k = clamp(*k, 0.0, 1.0, default);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::model::Note;
    use crate::project::sound::{InsertType, LfoSync, LfoTrigger, LfoWave};

    fn load_json(v: &serde_json::Value) -> Project {
        let (_dir, path) = temp();
        std::fs::write(&path, v.to_string()).unwrap();
        load(&path).unwrap()
    }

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
    fn the_last_drum_kit_survives_a_save() {
        let (_dir, path) = temp();
        let mut p = Project::default();
        let last = crate::audio::drums::kits().len() - 1;
        p.track_mut(TrackId::Drums).preset = last;
        save(&p, &path).unwrap();
        assert_eq!(load(&path).unwrap().track_mut(TrackId::Drums).preset, last);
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
        v["tracks"][0].as_object_mut().unwrap().remove("sound");
        v["tracks"][3]["preset"] = KIT_COUNT.into();
        v["tracks"][1]["params"]["engine"] = serde_json::json!([-2.0, 0.3, 7.0]);
        v["tracks"][1]["params"]["env_shape"] = 5.0.into();
        v["tracks"][1]["params"]["lfo_shape"] = (-1.0).into();
        v["tracks"][3]["pattern"]["notes"] = serde_json::json!([
            {"start": 0, "len": 24, "pitch": 12, "velocity": 0.8},
            {"start": 5000, "len": 24, "pitch": 0, "velocity": 0.8},
            {"start": 24, "len": 24, "pitch": 1, "velocity": 3.0}
        ]);
        std::fs::write(&path, v.to_string()).unwrap();
        let p = load(&path).unwrap();
        assert_eq!((p.tempo_bpm, p.tracks[0].sound.as_str(), p.tracks[3].preset), (200.0, "Warm Pad", 0));
        let lead = p.track(TrackId::Lead).params;
        assert_eq!((lead.engine, lead.env_shape, lead.lfo_shape), ([0.0, 0.3, 1.0], 1.0, 0.0));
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
        v["tracks"][2].as_object_mut().unwrap().remove("sound");
        v["tracks"][3]["pattern"].as_object_mut().unwrap().remove("notes");
        v["fx"].as_object_mut().unwrap().remove("master");
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("old.groove");
        std::fs::write(&path, v.to_string()).unwrap();
        let p = load(&path).unwrap();
        assert_eq!(p.tracks[1].params.tune, 0.5);
        assert_eq!(p.tracks[2].sound, "Sub Bass");
        assert!(p.tracks[3].pattern.notes().is_empty());
        assert_eq!(p.fx.master, 0.8);
    }

    #[test]
    fn new_sound_fields_default_to_todays_sound() {
        let p = TrackParams::default();
        assert_eq!((p.cutoff, p.resonance, p.sustain), (0.5, 0.5, 0.5));
        assert_eq!(
            (p.env_filter, p.env_pitch, p.lfo_pitch, p.lfo_filter, p.lfo_volume, p.chorus),
            (0.0, 0.0, 0.0, 0.0, 0.0, 0.0)
        );
        assert_eq!(
            (p.insert, p.insert_mix, p.lfo_sync, p.lfo_trigger, p.lfo_wave),
            (InsertType::Off, 1.0, LfoSync::Off, LfoTrigger::Free, LfoWave::Sine)
        );
        assert_eq!(p.insert_knobs[InsertType::Crush.index()], [0.6, 0.4, 1.0]);
        assert_eq!((p.engine, p.env_shape, p.lfo_shape, p.pan), ([0.5; 3], 0.0, 0.0, 0.0));
    }

    #[test]
    fn old_files_load_with_default_sound_fields() {
        let mut v = serde_json::to_value(Project::default()).unwrap();
        let params = v["tracks"][0]["params"].as_object_mut().unwrap();
        for key in [
            "cutoff", "resonance", "sustain", "env_filter", "env_pitch", "lfo_rate", "lfo_sync", "lfo_wave",
            "lfo_trigger", "lfo_pitch", "lfo_filter", "lfo_volume", "insert", "insert_knobs", "insert_mix", "chorus",
        ] {
            assert!(params.remove(key).is_some(), "{key} should exist");
        }
        assert_eq!(load_json(&v).tracks[0].params, Project::default().tracks[0].params);
    }

    #[test]
    fn sound_fields_round_trip() {
        let (_dir, path) = temp();
        let mut p = Project::default();
        let params = &mut p.tracks[2].params;
        params.lfo_sync = LfoSync::Sixteenth;
        params.lfo_wave = LfoWave::SampleHold;
        params.insert = InsertType::Fuzz;
        params.insert_knobs[InsertType::Fuzz.index()][0] = 0.9;
        params.env_pitch = -0.5;
        params.chorus = 0.3;
        save(&p, &path).unwrap();
        assert_eq!(load(&path).unwrap(), p);
    }

    #[test]
    fn unknown_sound_names_fall_back() {
        let mut v = serde_json::to_value(Project::default()).unwrap();
        let params = &mut v["tracks"][1]["params"];
        params["lfo_sync"] = "Bogus".into();
        params["lfo_wave"] = "Bogus".into();
        params["lfo_trigger"] = "Bogus".into();
        params["insert"] = "Reverse".into();
        let p = load_json(&v).tracks[1].params;
        assert_eq!((p.lfo_sync, p.lfo_wave, p.lfo_trigger, p.insert), (LfoSync::Off, LfoWave::Sine, LfoTrigger::Free, InsertType::Off));
    }

    #[test]
    fn each_insert_type_keeps_its_own_knobs() {
        let mut p = TrackParams { insert: InsertType::Fuzz, ..TrackParams::default() };
        p.insert_knobs[InsertType::Fuzz.index()] = [0.9, 0.2, 0.4];
        p.insert = InsertType::Crush;
        assert_eq!(p.active_insert_knobs(), InsertType::Crush.default_knobs());
        p.insert = InsertType::Fuzz;
        assert_eq!(p.active_insert_knobs(), [0.9, 0.2, 0.4]);
    }

    #[test]
    fn out_of_range_sound_values_are_clamped() {
        let mut v = serde_json::to_value(Project::default()).unwrap();
        let params = &mut v["tracks"][0]["params"];
        params["env_filter"] = 3.0.into();
        params["env_pitch"] = (-9.0).into();
        params["cutoff"] = 7.0.into();
        params["insert_knobs"][1][2] = (-2.0).into();
        params["insert_mix"] = 5.0.into();
        let p = load_json(&v).tracks[0].params;
        assert_eq!((p.env_filter, p.env_pitch, p.cutoff, p.insert_knobs[1][2], p.insert_mix), (1.0, -1.0, 1.0, 0.0, 1.0));
    }

    #[test]
    fn solo_round_trips_and_old_files_have_none() {
        let old = load_json(&serde_json::json!({"tracks": [{}, {}, {}, {}]}));
        assert!(old.tracks.iter().all(|t| !t.params.solo));
        let (_dir, path) = temp();
        let mut p = Project::default();
        p.tracks[2].params.solo = true;
        save(&p, &path).unwrap();
        assert!(load(&path).unwrap().tracks[2].params.solo);
    }

    #[test]
    fn old_files_load_with_centred_pan() {
        let mut v = serde_json::to_value(Project::default()).unwrap();
        for t in 0..4 {
            v["tracks"][t]["params"].as_object_mut().unwrap().remove("pan");
        }
        let (_dir, path) = temp();
        std::fs::write(&path, v.to_string()).unwrap();
        assert!(load(&path).unwrap().tracks.iter().all(|t| t.params.pan == 0.0));
    }

    #[test]
    fn old_per_track_numbers_load_as_the_same_sound() {
        let mut v = serde_json::to_value(Project::default()).unwrap();
        for (t, n) in [(0, 1), (1, 3), (2, 3)] {
            v["tracks"][t]["preset"] = n.into();
            v["tracks"][t].as_object_mut().unwrap().remove("sound");
        }
        let (_dir, path) = temp();
        std::fs::write(&path, v.to_string()).unwrap();
        let p = load(&path).unwrap();
        let sounds: Vec<_> = p.tracks[..3].iter().map(|t| t.sound.as_str()).collect();
        assert_eq!(sounds, ["E-Piano", "Acid Lead", "FM Bass"]);
    }

    #[test]
    fn sound_names_round_trip() {
        let mut p = Project::default();
        p.track_mut(TrackId::Lead).sound = "Warm Pad".into();
        let (_dir, path) = temp();
        save(&p, &path).unwrap();
        assert_eq!(load(&path).unwrap().track(TrackId::Lead).sound, "Warm Pad");
    }

    #[test]
    fn old_files_have_centred_engine_knobs_and_no_shape_modulation() {
        let mut v = serde_json::to_value(Project::default()).unwrap();
        for key in ["engine", "env_shape", "lfo_shape"] {
            v["tracks"][1]["params"].as_object_mut().unwrap().remove(key);
        }
        let (_dir, path) = temp();
        std::fs::write(&path, v.to_string()).unwrap();
        let p = load(&path).unwrap().tracks[1].params;
        assert_eq!((p.engine, p.env_shape, p.lfo_shape), ([0.5; 3], 0.0, 0.0));
    }
}
