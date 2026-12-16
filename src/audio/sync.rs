//! Works out which commands bring the audio thread in line with the project.

use super::protocol::AudioCommand;
use super::synth::index_of;
use crate::project::{Project, TrackId, TrackState};

/// Everything the audio thread needs: 5 global commands, then 3 per track.
pub fn full_sync(project: &Project, out: &mut Vec<AudioCommand>) {
    out.push(AudioCommand::SetTempo(project.tempo_bpm));
    out.push(AudioCommand::SetSwing(project.swing));
    out.push(AudioCommand::SetLoopTicks(project.loop_ticks()));
    out.push(AudioCommand::SetMetronome(project.metronome));
    out.push(AudioCommand::SetGlobalFx(project.fx));
    for track in TrackId::ALL {
        let state = project.track(track);
        out.push(AudioCommand::SetPattern { track, pattern: Box::new(state.pattern.clone()) });
        out.push(AudioCommand::SetTrackParams { track, params: state.params });
        out.push(AudioCommand::SetPreset { track, preset: preset_index(track, state) });
    }
}

/// The number the audio thread knows the track's sound by: a library index, or the drum kit.
fn preset_index(track: TrackId, state: &TrackState) -> usize {
    if track.is_synth() { index_of(track, &state.sound) } else { state.preset }
}

/// Only the commands for what changed between `prev` and `next`.
/// Scale, root, chord mode and quantize only matter to the UI, so they send nothing.
pub fn diff_commands(prev: &Project, next: &Project, out: &mut Vec<AudioCommand>) {
    if prev.tempo_bpm != next.tempo_bpm {
        out.push(AudioCommand::SetTempo(next.tempo_bpm));
    }
    if prev.swing != next.swing {
        out.push(AudioCommand::SetSwing(next.swing));
    }
    if prev.loop_ticks() != next.loop_ticks() {
        out.push(AudioCommand::SetLoopTicks(next.loop_ticks()));
    }
    if prev.metronome != next.metronome {
        out.push(AudioCommand::SetMetronome(next.metronome));
    }
    if prev.fx != next.fx {
        out.push(AudioCommand::SetGlobalFx(next.fx));
    }
    for track in TrackId::ALL {
        let (a, b) = (prev.track(track), next.track(track));
        if a.pattern != b.pattern {
            out.push(AudioCommand::SetPattern { track, pattern: Box::new(b.pattern.clone()) });
        }
        if a.params != b.params {
            out.push(AudioCommand::SetTrackParams { track, params: b.params });
        }
        if preset_index(track, a) != preset_index(track, b) {
            out.push(AudioCommand::SetPreset { track, preset: preset_index(track, b) });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::music::scale::Scale;
    use crate::project::{Note, TrackId};

    fn diff(a: &Project, b: &Project) -> Vec<AudioCommand> {
        let mut out = vec![];
        diff_commands(a, b, &mut out);
        out
    }

    #[test]
    fn full_sync_covers_everything() {
        let mut out = vec![];
        full_sync(&Project::default(), &mut out);
        assert_eq!(out.len(), 17);
        assert!(out.contains(&AudioCommand::SetTempo(110.0)));
        assert!(out.contains(&AudioCommand::SetLoopTicks(768)));
        let warm_pad = crate::audio::synth::index_of(TrackId::Chords, "Warm Pad");
        assert!(out.contains(&AudioCommand::SetPreset { track: TrackId::Chords, preset: warm_pad }));
    }

    #[test]
    fn identical_projects_emit_nothing() {
        let p = Project::default();
        assert!(diff(&p, &p).is_empty());
    }

    #[test]
    fn tempo_change_emits_set_tempo() {
        let p = Project::default();
        let mut q = p.clone();
        q.tempo_bpm = 120.0;
        assert_eq!(diff(&p, &q), [AudioCommand::SetTempo(120.0)]);
    }

    #[test]
    fn one_pattern_change_emits_one_set_pattern() {
        let p = Project::default();
        let mut q = p.clone();
        q.track_mut(TrackId::Bass).pattern.insert(Note { start: 0, len: 24, pitch: 36, velocity: 0.8 });
        assert!(matches!(diff(&p, &q)[..], [AudioCommand::SetPattern { track: TrackId::Bass, .. }]));
    }

    #[test]
    fn param_and_preset_changes() {
        let p = Project::default();
        let mut q = p.clone();
        q.track_mut(TrackId::Lead).params.volume = 0.3;
        q.track_mut(TrackId::Lead).sound = "Acid Lead".into();
        let d = diff(&p, &q);
        assert_eq!(d.len(), 2);
        let acid = crate::audio::synth::index_of(TrackId::Lead, "Acid Lead");
        assert!(d.contains(&AudioCommand::SetPreset { track: TrackId::Lead, preset: acid }));
    }

    #[test]
    fn scale_and_input_settings_emit_nothing() {
        let p = Project::default();
        let mut q = p.clone();
        q.scale = Scale::Major;
        q.root = 2;
        q.chord_mode = false;
        q.quantize = false;
        assert!(diff(&p, &q).is_empty());
    }

    #[test]
    fn loop_swing_metronome_and_fx_changes() {
        let p = Project::default();
        let mut q = p.clone();
        q.loop_bars = crate::project::LoopBars::Four;
        q.swing = 0.5;
        q.metronome = true;
        q.fx.feedback = 0.7;
        let d = diff(&p, &q);
        assert!(d.contains(&AudioCommand::SetLoopTicks(1536)));
        assert!(d.contains(&AudioCommand::SetSwing(0.5)));
        assert!(d.contains(&AudioCommand::SetMetronome(true)));
        assert!(d.contains(&AudioCommand::SetGlobalFx(q.fx)));
    }
}
