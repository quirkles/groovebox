//! The synth sounds. Names are fixed by the spec; the numbers get tuned by ear.

use crate::audio::dsp::env::AdsrParams;
use crate::audio::dsp::filter::FilterType;
use crate::audio::dsp::osc::Wave;
use crate::audio::params::centred;
use crate::project::{DEFAULT_SOUNDS, TrackId};

/// Four-operator FM: sine operators pushing each other's phase around, wired by one of the
/// classic algorithms.
#[derive(Clone, Copy, Debug)]
pub struct Fm {
    /// 1..=8: the classic 4-operator set. Operator 1 is always a carrier at the note's pitch.
    pub algorithm: u8,
    /// Operators 2, 3 and 4, as multiples of the note's frequency.
    pub ratios: [f32; 3],
    /// Operators 2, 3 and 4: how hard each one modulates, or how loud it is when it's a carrier.
    pub levels: [f32; 3],
    /// How hard the modulators push at note start.
    pub amount: f32,
    /// Seconds for the brightness to settle.
    pub decay: f32,
    /// 0..=1: operator 1 modulating itself, which is heard in every algorithm.
    pub feedback: f32,
    /// 0: one copy, centred. Above 0: two copies, one each side, this many cents apart.
    pub stereo_detune_cents: f32,
}

/// What every FM sound starts from: a two-operator stack (2 into 1), no feedback, centred.
pub(crate) const BASE_FM: Fm = Fm {
    algorithm: 1,
    ratios: [1.0, 1.0, 1.0],
    levels: [1.0, 0.0, 0.0],
    amount: 1.0,
    decay: 0.5,
    feedback: 0.0,
    stereo_detune_cents: 0.0,
};

/// What a sound is for; the sound picker groups sounds by kind, in this order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Bass,
    Keys,
    Organ,
    Pad,
    Lead,
    PluckBell,
    Stab,
    Fx,
}

impl Kind {
    pub const ALL: [Kind; 8] = [Kind::Bass, Kind::Keys, Kind::Organ, Kind::Pad, Kind::Lead, Kind::PluckBell, Kind::Stab, Kind::Fx];

    pub fn name(self) -> &'static str {
        match self {
            Kind::Bass => "Bass",
            Kind::Keys => "Keys",
            Kind::Organ => "Organ",
            Kind::Pad => "Pad",
            Kind::Lead => "Lead",
            Kind::PluckBell => "Pluck & Bell",
            Kind::Stab => "Stab",
            Kind::Fx => "FX",
        }
    }
}

/// The classic synth: two oscillators per copy, up to seven detuned copies, a sub and noise.
#[derive(Clone, Copy, Debug)]
pub struct Analog {
    pub osc1: Wave,
    pub osc2: Wave,
    pub osc2_semitones: f32,
    pub osc2_detune_cents: f32,
    /// 0 = only osc1, 1 = only osc2.
    pub osc_mix: f32,
    /// A sine an octave below.
    pub sub_level: f32,
    pub noise_level: f32,
    /// 0.05..=0.95, used by Wave::Pulse.
    pub pulse_width: f32,
    /// 1..=7 copies of the oscillator pair per note.
    pub unison: u8,
    /// Cents between the lowest and highest copy.
    pub unison_detune_cents: f32,
    /// 0..=1: 0 puts every copy in the centre.
    pub width: f32,
}

/// How a sound makes its raw tone, before the filter.
#[derive(Clone, Copy, Debug)]
pub enum Engine {
    Analog(Analog),
    Fm(Fm),
}

/// Which engine a sound uses, for labelling its knobs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EngineKind {
    Analog,
    Fm,
}

/// The FM amount at the top of the Shape knob's range.
const FM_AMOUNT_TOP: f32 = 10.0;
/// The narrowest and widest pulse the Shape knob reaches.
const PULSE_NARROW: f32 = 0.05;
const PULSE_WIDE: f32 = 0.95;
/// How far Detune can push osc 2 past a 1-copy sound's own detune, in cents.
const DETUNE_REACH: f32 = 40.0;

impl SynthPreset {
    pub fn engine_kind(&self) -> EngineKind {
        match self.engine {
            Engine::Analog(_) => EngineKind::Analog,
            Engine::Fm(_) => EngineKind::Fm,
        }
    }

    /// The sound with its second and third engine knobs applied: Detune and Width, or Ratio and
    /// Feedback. Shape is applied note by note, since the envelope and LFO move it too. Knobs at
    /// 0.5 leave the sound exactly as it was made.
    pub fn with_engine_knobs(&self, [_, b, c]: [f32; 3]) -> SynthPreset {
        let engine = match self.engine {
            Engine::Analog(a) if a.unison > 1 => Engine::Analog(Analog {
                unison_detune_cents: centred(b, 0.0, a.unison_detune_cents, (2.0 * a.unison_detune_cents).max(50.0)),
                width: centred(c, 0.0, a.width, 1.0),
                ..a
            }),
            Engine::Analog(a) => Engine::Analog(Analog {
                osc2_detune_cents: centred(b, 0.0, a.osc2_detune_cents, a.osc2_detune_cents + DETUNE_REACH),
                width: centred(c, 0.0, a.width, 1.0),
                ..a
            }),
            Engine::Fm(f) => {
                // Below 1 the modulators drop toward mellow sub-ratios; above, they stretch to clangy ones.
                let stretch = centred(b, 0.5, 1.0, 3.5);
                Engine::Fm(Fm { ratios: f.ratios.map(|r| r * stretch), feedback: centred(c, 0.0, f.feedback, 1.0), ..f })
            }
        };
        SynthPreset { engine, ..*self }
    }
}

impl Engine {
    /// The sound's Shape as 0..=1: pulse width on analog sounds with a pulse oscillator, else the
    /// balance of osc 1 and osc 2; the FM amount on FM sounds.
    pub fn shape(&self) -> f32 {
        match self {
            Engine::Analog(a) if a.has_pulse() => (a.pulse_width - PULSE_NARROW) / (PULSE_WIDE - PULSE_NARROW),
            Engine::Analog(a) => a.osc_mix,
            Engine::Fm(f) => f.amount / FM_AMOUNT_TOP,
        }
        .clamp(0.0, 1.0)
    }

    /// The engine with its Shape set to `shape` (0..=1), the inverse of `shape`.
    pub fn with_shape(self, shape: f32) -> Engine {
        match self {
            Engine::Analog(a) if a.has_pulse() => {
                Engine::Analog(Analog { pulse_width: PULSE_NARROW + (PULSE_WIDE - PULSE_NARROW) * shape, ..a })
            }
            Engine::Analog(a) => Engine::Analog(Analog { osc_mix: shape, ..a }),
            Engine::Fm(f) => Engine::Fm(Fm { amount: FM_AMOUNT_TOP * shape, ..f }),
        }
    }
}

impl Analog {
    fn has_pulse(&self) -> bool {
        self.osc1 == Wave::Pulse || self.osc2 == Wave::Pulse
    }
}

/// A note starts `semitones` above its pitch and falls to it over `time` seconds.
#[derive(Clone, Copy, Debug)]
pub struct PitchDrop {
    pub semitones: f32,
    pub time: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct SynthPreset {
    pub name: &'static str,
    pub kind: Kind,
    pub engine: Engine,
    pub filter_type: FilterType,
    pub cutoff_hz: f32,
    /// Filter Q: 0.7 is flat, higher rings.
    pub resonance: f32,
    /// How far the filter envelope opens the cutoff, in Hz.
    pub filter_env_hz: f32,
    pub filter_env: AdsrParams,
    pub amp_env: AdsrParams,
    /// Saturation after the filter: 0 = clean.
    pub drive: f32,
    pub pitch_drop: PitchDrop,
    /// Seconds to slide between legato notes (mono tracks only).
    pub glide: f32,
    pub gain: f32,
}

pub(crate) const fn env(attack: f32, decay: f32, sustain: f32, release: f32) -> AdsrParams {
    AdsrParams { attack, decay, sustain, release }
}

/// What every analog sound starts from: one copy, in the centre, a square-shaped pulse.
pub(crate) const BASE_ANALOG: Analog = Analog {
    osc1: Wave::Saw,
    osc2: Wave::Saw,
    osc2_semitones: 0.0,
    osc2_detune_cents: 0.0,
    osc_mix: 0.0,
    sub_level: 0.0,
    noise_level: 0.0,
    pulse_width: 0.5,
    unison: 1,
    unison_detune_cents: 0.0,
    width: 0.0,
};

/// What every sound starts from: analog, 12 dB low-pass, no drive, no pitch drop.
pub(crate) const BASE: SynthPreset = SynthPreset {
    name: "",
    kind: Kind::Lead,
    engine: Engine::Analog(BASE_ANALOG),
    filter_type: FilterType::Lp12,
    cutoff_hz: 4_000.0,
    resonance: 0.7,
    filter_env_hz: 0.0,
    filter_env: env(0.01, 0.2, 0.0, 0.2),
    amp_env: env(0.005, 0.2, 0.8, 0.2),
    drive: 0.0,
    pitch_drop: PitchDrop { semitones: 0.0, time: 0.1 },
    glide: 0.0,
    gain: 0.3,
};

/// Every sound, in kind order (see `Kind`).
const LIBRARY: &[SynthPreset] = &[
    SynthPreset {
        name: "Sub Bass",
        kind: Kind::Bass,
        engine: Engine::Analog(Analog {
            osc1: Wave::Sine,
            osc2: Wave::Triangle,
            osc_mix: 0.2,
            ..BASE_ANALOG
        }),
        cutoff_hz: 800.0,
        amp_env: env(0.005, 0.2, 0.9, 0.12),
        gain: 0.55,
        ..BASE
    },
    SynthPreset {
        name: "Acid Bass",
        kind: Kind::Bass,
        // A quiet, slightly detuned second saw gives the Shape, Detune and Width knobs something to move.
        engine: Engine::Analog(Analog { osc2_detune_cents: 7.0, osc_mix: 0.15, ..BASE_ANALOG }),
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
        kind: Kind::Bass,
        engine: Engine::Analog(Analog {
            osc1: Wave::Square,
            osc_mix: 0.5,
            sub_level: 0.4,
            ..BASE_ANALOG
        }),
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
        kind: Kind::Bass,
        engine: Engine::Fm(Fm { amount: 3.0, decay: 0.25, ..BASE_FM }),
        cutoff_hz: 3_000.0,
        amp_env: env(0.002, 0.4, 0.5, 0.1),
        gain: 0.45,
        ..BASE
    },
    SynthPreset {
        name: "E-Piano",
        kind: Kind::Keys,
        engine: Engine::Fm(Fm { amount: 1.8, decay: 0.5, ..BASE_FM }),
        cutoff_hz: 8_000.0,
        amp_env: env(0.002, 1.5, 0.15, 0.4),
        gain: 0.22,
        ..BASE
    },
    SynthPreset {
        name: "Organ",
        kind: Kind::Organ,
        engine: Engine::Analog(Analog {
            osc1: Wave::Sine,
            osc2: Wave::Sine,
            osc2_semitones: 12.0,
            osc_mix: 0.4,
            sub_level: 0.5,
            ..BASE_ANALOG
        }),
        cutoff_hz: 6_000.0,
        amp_env: env(0.01, 0.1, 1.0, 0.08),
        gain: 0.14,
        ..BASE
    },
    SynthPreset {
        name: "Warm Pad",
        kind: Kind::Pad,
        engine: Engine::Analog(Analog {
            osc2_detune_cents: 12.0,
            osc_mix: 0.5,
            ..BASE_ANALOG
        }),
        cutoff_hz: 900.0,
        resonance: 0.8,
        filter_env_hz: 600.0,
        filter_env: env(0.6, 1.0, 0.4, 1.0),
        amp_env: env(0.35, 0.5, 0.85, 1.2),
        gain: 0.16,
        ..BASE
    },
    SynthPreset {
        name: "Strings",
        kind: Kind::Pad,
        engine: Engine::Analog(Analog {
            osc2_detune_cents: 18.0,
            osc_mix: 0.5,
            ..BASE_ANALOG
        }),
        cutoff_hz: 2_500.0,
        amp_env: env(0.5, 0.5, 0.9, 1.0),
        gain: 0.15,
        ..BASE
    },
    SynthPreset {
        name: "Saw Lead",
        kind: Kind::Lead,
        engine: Engine::Analog(Analog {
            osc2_detune_cents: 8.0,
            osc_mix: 0.5,
            ..BASE_ANALOG
        }),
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
        kind: Kind::Lead,
        engine: Engine::Analog(Analog {
            osc1: Wave::Square,
            osc2: Wave::Square,
            osc2_semitones: 12.0,
            osc_mix: 0.25,
            ..BASE_ANALOG
        }),
        cutoff_hz: 3_000.0,
        resonance: 0.8,
        amp_env: env(0.005, 0.2, 0.8, 0.2),
        glide: 0.04,
        gain: 0.3,
        ..BASE
    },
    SynthPreset {
        name: "Soft Sine",
        kind: Kind::Lead,
        engine: Engine::Analog(Analog {
            osc1: Wave::Sine,
            osc2: Wave::Triangle,
            osc_mix: 0.2,
            ..BASE_ANALOG
        }),
        cutoff_hz: 5_000.0,
        amp_env: env(0.05, 0.2, 0.9, 0.4),
        glide: 0.08,
        gain: 0.4,
        ..BASE
    },
    SynthPreset {
        name: "Acid Lead",
        kind: Kind::Lead,
        engine: Engine::Analog(Analog { osc2_detune_cents: 7.0, osc_mix: 0.15, ..BASE_ANALOG }),
        cutoff_hz: 500.0,
        resonance: 3.5,
        filter_env_hz: 3_000.0,
        filter_env: env(0.001, 0.18, 0.0, 0.1),
        amp_env: env(0.002, 0.3, 0.7, 0.15),
        glide: 0.06,
        gain: 0.3,
        ..BASE
    },
    SynthPreset {
        name: "Pluck",
        kind: Kind::PluckBell,
        engine: Engine::Analog(Analog {
            osc2: Wave::Square,
            osc_mix: 0.3,
            ..BASE_ANALOG
        }),
        cutoff_hz: 400.0,
        resonance: 1.2,
        filter_env_hz: 4_000.0,
        filter_env: env(0.001, 0.25, 0.0, 0.2),
        amp_env: env(0.002, 0.6, 0.0, 0.3),
        gain: 0.2,
        ..BASE
    },
];

/// Every synth sound, grouped by kind. Any synth track can load any of them.
pub fn library() -> &'static [SynthPreset] {
    LIBRARY
}

/// The library's indices grouped by kind, in kind order; kinds with no sounds are left out.
pub fn library_by_kind() -> Vec<(Kind, Vec<usize>)> {
    Kind::ALL
        .into_iter()
        .map(|kind| (kind, (0..LIBRARY.len()).filter(|&i| LIBRARY[i].kind == kind).collect::<Vec<_>>()))
        .filter(|(_, sounds)| !sounds.is_empty())
        .collect()
}

/// Where the sound called `name` is in the library. An unknown name gives the track's default
/// sound; Drums gives 0.
pub fn index_of(track: TrackId, name: &str) -> usize {
    let find = |n: &str| LIBRARY.iter().position(|p| p.name == n);
    let default = || DEFAULT_SOUNDS.get(track.index()).and_then(|d| find(d)).unwrap_or(0);
    find(name).unwrap_or_else(default)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn library_lists_the_original_sounds_by_kind() {
        let names: Vec<_> = library().iter().map(|p| p.name).collect();
        assert_eq!(
            names,
            [
                "Sub Bass", "Acid Bass", "Pluck Bass", "FM Bass", "E-Piano", "Organ", "Warm Pad", "Strings", "Saw Lead",
                "Square Lead", "Soft Sine", "Acid Lead", "Pluck"
            ]
        );
    }

    #[test]
    fn library_is_in_kind_order_with_unique_names() {
        assert!(library().windows(2).all(|w| w[0].kind <= w[1].kind));
        let mut names: Vec<_> = library().iter().map(|p| p.name).collect();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), library().len());
    }

    #[test]
    fn kinds_with_no_sounds_are_left_out() {
        let kinds: Vec<_> = library_by_kind().into_iter().map(|(k, _)| k).collect();
        assert_eq!(kinds, [Kind::Bass, Kind::Keys, Kind::Organ, Kind::Pad, Kind::Lead, Kind::PluckBell]);
    }

    #[test]
    fn unknown_names_fall_back_to_the_track_default() {
        let name = |t, n| library()[index_of(t, n)].name;
        assert_eq!(name(TrackId::Lead, "Acid Lead"), "Acid Lead");
        assert_eq!(name(TrackId::Lead, "No Such Sound"), "Saw Lead");
        assert_eq!(name(TrackId::Bass, ""), "Sub Bass");
        assert_eq!(name(TrackId::Chords, "Nope"), "Warm Pad");
    }
}
