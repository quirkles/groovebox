//! The synth sounds. Names are fixed by the spec; the numbers get tuned by ear.

use crate::audio::dsp::env::AdsrParams;
use crate::audio::dsp::osc::Wave;
use crate::project::TrackId;

/// Two-operator FM: a sine carrier whose phase is pushed around by a sine modulator.
#[derive(Clone, Copy, Debug)]
pub struct Fm {
    /// Modulator frequency as a multiple of the note's.
    pub ratio: f32,
    /// How hard the modulator pushes at note start.
    pub index: f32,
    /// Seconds for the brightness to settle.
    pub index_decay: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct SynthPreset {
    pub name: &'static str,
    pub osc1: Wave,
    pub osc2: Wave,
    pub osc2_semitones: f32,
    pub osc2_detune_cents: f32,
    /// 0 = only osc1, 1 = only osc2.
    pub osc_mix: f32,
    /// A sine an octave below.
    pub sub_level: f32,
    pub noise_level: f32,
    /// When set, the voice is FM and the oscillator fields are ignored.
    pub fm: Option<Fm>,
    pub cutoff_hz: f32,
    /// Filter Q: 0.7 is flat, higher rings.
    pub resonance: f32,
    /// How far the filter envelope opens the cutoff, in Hz.
    pub filter_env_hz: f32,
    pub filter_env: AdsrParams,
    pub amp_env: AdsrParams,
    /// Seconds to slide between legato notes (mono tracks only).
    pub glide: f32,
    pub gain: f32,
}

const fn env(attack: f32, decay: f32, sustain: f32, release: f32) -> AdsrParams {
    AdsrParams { attack, decay, sustain, release }
}

const BASE: SynthPreset = SynthPreset {
    name: "",
    osc1: Wave::Saw,
    osc2: Wave::Saw,
    osc2_semitones: 0.0,
    osc2_detune_cents: 0.0,
    osc_mix: 0.0,
    sub_level: 0.0,
    noise_level: 0.0,
    fm: None,
    cutoff_hz: 4_000.0,
    resonance: 0.7,
    filter_env_hz: 0.0,
    filter_env: env(0.01, 0.2, 0.0, 0.2),
    amp_env: env(0.005, 0.2, 0.8, 0.2),
    glide: 0.0,
    gain: 0.3,
};

const CHORDS: [SynthPreset; 5] = [
    SynthPreset {
        name: "Warm Pad",
        osc2_detune_cents: 12.0,
        osc_mix: 0.5,
        cutoff_hz: 900.0,
        resonance: 0.8,
        filter_env_hz: 600.0,
        filter_env: env(0.6, 1.0, 0.4, 1.0),
        amp_env: env(0.35, 0.5, 0.85, 1.2),
        gain: 0.16,
        ..BASE
    },
    SynthPreset {
        name: "E-Piano",
        fm: Some(Fm { ratio: 1.0, index: 1.8, index_decay: 0.5 }),
        cutoff_hz: 8_000.0,
        amp_env: env(0.002, 1.5, 0.15, 0.4),
        gain: 0.22,
        ..BASE
    },
    SynthPreset {
        name: "Pluck",
        osc2: Wave::Square,
        osc_mix: 0.3,
        cutoff_hz: 400.0,
        resonance: 1.2,
        filter_env_hz: 4_000.0,
        filter_env: env(0.001, 0.25, 0.0, 0.2),
        amp_env: env(0.002, 0.6, 0.0, 0.3),
        gain: 0.2,
        ..BASE
    },
    SynthPreset {
        name: "Organ",
        osc1: Wave::Sine,
        osc2: Wave::Sine,
        osc2_semitones: 12.0,
        osc_mix: 0.4,
        sub_level: 0.5,
        cutoff_hz: 6_000.0,
        amp_env: env(0.01, 0.1, 1.0, 0.08),
        gain: 0.14,
        ..BASE
    },
    SynthPreset {
        name: "Strings",
        osc2_detune_cents: 18.0,
        osc_mix: 0.5,
        cutoff_hz: 2_500.0,
        amp_env: env(0.5, 0.5, 0.9, 1.0),
        gain: 0.15,
        ..BASE
    },
];

const LEAD: [SynthPreset; 4] = [
    SynthPreset {
        name: "Saw Lead",
        osc2_detune_cents: 8.0,
        osc_mix: 0.5,
        cutoff_hz: 2_500.0,
        resonance: 1.0,
        filter_env_hz: 2_000.0,
        filter_env: env(0.005, 0.3, 0.3, 0.3),
        amp_env: env(0.005, 0.2, 0.8, 0.25),
        glide: 0.05,
        gain: 0.32,
        ..BASE
    },
    SynthPreset {
        name: "Square Lead",
        osc1: Wave::Square,
        osc2: Wave::Square,
        osc2_semitones: 12.0,
        osc_mix: 0.25,
        cutoff_hz: 3_000.0,
        resonance: 0.8,
        amp_env: env(0.005, 0.2, 0.8, 0.2),
        glide: 0.04,
        gain: 0.3,
        ..BASE
    },
    SynthPreset {
        name: "Soft Sine",
        osc1: Wave::Sine,
        osc2: Wave::Triangle,
        osc_mix: 0.2,
        cutoff_hz: 5_000.0,
        amp_env: env(0.05, 0.2, 0.9, 0.4),
        glide: 0.08,
        gain: 0.4,
        ..BASE
    },
    SynthPreset {
        name: "Acid Lead",
        cutoff_hz: 500.0,
        resonance: 3.5,
        filter_env_hz: 3_000.0,
        filter_env: env(0.001, 0.18, 0.0, 0.1),
        amp_env: env(0.002, 0.3, 0.7, 0.15),
        glide: 0.06,
        gain: 0.3,
        ..BASE
    },
];

const BASS: [SynthPreset; 4] = [
    SynthPreset {
        name: "Sub Bass",
        osc1: Wave::Sine,
        osc2: Wave::Triangle,
        osc_mix: 0.2,
        cutoff_hz: 800.0,
        amp_env: env(0.005, 0.2, 0.9, 0.12),
        gain: 0.55,
        ..BASE
    },
    SynthPreset {
        name: "Acid Bass",
        cutoff_hz: 300.0,
        resonance: 3.0,
        filter_env_hz: 2_500.0,
        filter_env: env(0.001, 0.2, 0.0, 0.1),
        amp_env: env(0.002, 0.3, 0.6, 0.1),
        glide: 0.06,
        gain: 0.4,
        ..BASE
    },
    SynthPreset {
        name: "Pluck Bass",
        osc1: Wave::Square,
        osc_mix: 0.5,
        sub_level: 0.4,
        cutoff_hz: 300.0,
        resonance: 1.0,
        filter_env_hz: 1_500.0,
        filter_env: env(0.001, 0.15, 0.0, 0.1),
        amp_env: env(0.002, 0.35, 0.0, 0.1),
        gain: 0.45,
        ..BASE
    },
    SynthPreset {
        name: "FM Bass",
        fm: Some(Fm { ratio: 1.0, index: 3.0, index_decay: 0.25 }),
        cutoff_hz: 3_000.0,
        amp_env: env(0.002, 0.4, 0.5, 0.1),
        gain: 0.45,
        ..BASE
    },
];

/// The presets for a synth track; empty for Drums.
pub fn presets_for(track: TrackId) -> &'static [SynthPreset] {
    match track {
        TrackId::Chords => &CHORDS,
        TrackId::Lead => &LEAD,
        TrackId::Bass => &BASS,
        TrackId::Drums => &[],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::PRESET_COUNTS;
    use TrackId::{Bass, Chords, Lead};

    #[test]
    fn preset_names() {
        let names = |t| presets_for(t).iter().map(|p| p.name).collect::<Vec<_>>();
        assert_eq!(names(Chords), ["Warm Pad", "E-Piano", "Pluck", "Organ", "Strings"]);
        assert_eq!(names(Lead), ["Saw Lead", "Square Lead", "Soft Sine", "Acid Lead"]);
        assert_eq!(names(Bass), ["Sub Bass", "Acid Bass", "Pluck Bass", "FM Bass"]);
        for t in [Chords, Lead, Bass] {
            assert_eq!(presets_for(t).len(), PRESET_COUNTS[t.index()]);
        }
        assert!(presets_for(TrackId::Drums).is_empty());
    }
}
