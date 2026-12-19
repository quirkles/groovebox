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
    /// The pulse width swinging back and forth by itself, as on a Juno's strings.
    pub pwm: Pwm,
    /// The sub-oscillator's wave: a sine, or a square as on the SH-101.
    pub sub_wave: Wave,
    /// Hard sync: osc 2 restarts its cycle every time osc 1 finishes one.
    pub sync: bool,
    /// The filter envelope pushes osc 2's pitch up by up to this many semitones. With sync on,
    /// that's the classic sync sweep.
    pub osc2_env_semitones: f32,
}

/// A pulse wave's width moving on its own: ±`depth` around its setting, `rate_hz` times a second.
#[derive(Clone, Copy, Debug)]
pub struct Pwm {
    pub rate_hz: f32,
    pub depth: f32,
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
/// How far above osc 1 the Shape knob can take a synced osc 2, in semitones.
pub(crate) const SYNC_TOP_SEMITONES: f32 = 24.0;
/// How far Detune pushes osc 2 flat (left) or sharp (right) of a 1-copy sound's own detune, in cents.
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
                osc2_detune_cents: centred(
                    b,
                    a.osc2_detune_cents - DETUNE_REACH,
                    a.osc2_detune_cents,
                    a.osc2_detune_cents + DETUNE_REACH,
                ),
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
            Engine::Analog(a) if a.sync => a.osc2_semitones / SYNC_TOP_SEMITONES,
            Engine::Analog(a) if a.has_pulse() => (a.pulse_width - PULSE_NARROW) / (PULSE_WIDE - PULSE_NARROW),
            Engine::Analog(a) => a.osc_mix,
            Engine::Fm(f) => f.amount / FM_AMOUNT_TOP,
        }
        .clamp(0.0, 1.0)
    }

    /// The engine with its Shape set to `shape` (0..=1), the inverse of `shape`.
    pub fn with_shape(self, shape: f32) -> Engine {
        match self {
            Engine::Analog(a) if a.sync => Engine::Analog(Analog { osc2_semitones: SYNC_TOP_SEMITONES * shape, ..a }),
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
    pwm: Pwm { rate_hz: 0.0, depth: 0.0 },
    sub_wave: Wave::Sine,
    sync: false,
    osc2_env_semitones: 0.0,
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

/// Every sound, in kind order (see `Kind`). Gains are set so one note of each is about as loud
/// as the others (see `every_sound_is_about_as_loud`).
const LIBRARY: &[SynthPreset] = &[
    // Bass
    SynthPreset {
        name: "Sub Bass",
        kind: Kind::Bass,
        // A sine with a softer triangle an octave up. Laptop speakers play little of a sine this
        // low; the octave and its overtones are what they carry.
        engine: Engine::Analog(Analog {
            osc1: Wave::Sine,
            osc2: Wave::Triangle,
            osc2_semitones: 12.0,
            osc_mix: 0.45,
            ..BASE_ANALOG
        }),
        cutoff_hz: 800.0,
        amp_env: env(0.005, 0.2, 0.9, 0.12),
        gain: 0.253,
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
        gain: 0.238,
        ..BASE
    },
    SynthPreset {
        name: "Pluck Bass",
        kind: Kind::Bass,
        // A saw over a square an octave down. They share no harmonics, so the level never
        // depends on where the two oscillators are in their cycles.
        engine: Engine::Analog(Analog { osc2: Wave::Square, osc2_semitones: -12.0, osc_mix: 0.35, ..BASE_ANALOG }),
        cutoff_hz: 300.0,
        resonance: 1.0,
        filter_env_hz: 1_500.0,
        filter_env: env(0.001, 0.15, 0.0, 0.1),
        amp_env: env(0.002, 0.35, 0.0, 0.1),
        gain: 0.6,
        ..BASE
    },
    SynthPreset {
        name: "FM Bass",
        kind: Kind::Bass,
        engine: Engine::Fm(Fm { amount: 3.0, decay: 0.25, ..BASE_FM }),
        cutoff_hz: 3_000.0,
        amp_env: env(0.002, 0.4, 0.5, 0.1),
        gain: 0.306,
        ..BASE
    },
    SynthPreset {
        name: "Reese Bass",
        kind: Kind::Bass,
        // Detuned saws beating against each other, with a saw an octave down for weight.
        engine: Engine::Analog(Analog {
            osc2_semitones: -12.0,
            osc_mix: 0.35,
            unison: 3,
            unison_detune_cents: 30.0,
            width: 0.35,
            ..BASE_ANALOG
        }),
        filter_type: FilterType::Lp24,
        cutoff_hz: 700.0,
        resonance: 1.2,
        filter_env_hz: 400.0,
        filter_env: env(0.005, 0.4, 0.3, 0.2),
        amp_env: env(0.005, 0.3, 0.9, 0.15),
        drive: 0.2,
        glide: 0.05,
        gain: 0.249,
        ..BASE
    },
    SynthPreset {
        name: "Fat Bass",
        kind: Kind::Bass,
        engine: Engine::Analog(Analog {
            osc2: Wave::Square,
            osc2_detune_cents: 5.0,
            osc_mix: 0.4,
            sub_level: 0.5,
            ..BASE_ANALOG
        }),
        filter_type: FilterType::Lp24,
        cutoff_hz: 450.0,
        resonance: 1.5,
        filter_env_hz: 900.0,
        filter_env: env(0.002, 0.25, 0.0, 0.1),
        amp_env: env(0.003, 0.3, 0.8, 0.12),
        drive: 0.5,
        glide: 0.03,
        gain: 0.193,
        ..BASE
    },
    SynthPreset {
        name: "808 Bass",
        kind: Kind::Bass,
        // A long sine that drops into its note, driven for grit.
        engine: Engine::Analog(Analog { osc1: Wave::Sine, osc2: Wave::Triangle, osc_mix: 0.15, ..BASE_ANALOG }),
        cutoff_hz: 2_000.0,
        amp_env: env(0.002, 1.5, 0.3, 0.25),
        drive: 0.6,
        pitch_drop: PitchDrop { semitones: 12.0, time: 0.07 },
        glide: 0.04,
        gain: 0.221,
        ..BASE
    },
    SynthPreset {
        name: "101 Bass",
        kind: Kind::Bass,
        // After SH-101 basslines: a saw with some pulse mixed in, a square sub an octave down, and
        // a resonant filter that blips open on every note. Shape is the pulse width.
        engine: Engine::Analog(Analog {
            osc2: Wave::Pulse,
            osc_mix: 0.3,
            sub_level: 0.7,
            sub_wave: Wave::Square,
            ..BASE_ANALOG
        }),
        filter_type: FilterType::Lp24,
        cutoff_hz: 300.0,
        resonance: 2.0,
        filter_env_hz: 2_500.0,
        filter_env: env(0.001, 0.18, 0.0, 0.1),
        amp_env: env(0.002, 0.3, 0.8, 0.1),
        drive: 0.2,
        gain: 0.116,
        ..BASE
    },
    // Keys
    SynthPreset {
        name: "E-Piano",
        kind: Kind::Keys,
        engine: Engine::Fm(Fm { amount: 1.8, decay: 0.5, stereo_detune_cents: 4.0, ..BASE_FM }),
        cutoff_hz: 8_000.0,
        amp_env: env(0.002, 1.5, 0.15, 0.4),
        gain: 0.312,
        ..BASE
    },
    SynthPreset {
        name: "Tine Keys",
        kind: Kind::Keys,
        // A warm body (2 into 1) plus a bright tine that fades fast (4 into 3, a high ratio).
        engine: Engine::Fm(Fm {
            algorithm: 5,
            ratios: [1.0, 1.0, 14.0],
            levels: [1.0, 0.5, 0.35],
            amount: 1.4,
            decay: 0.6,
            feedback: 0.1,
            stereo_detune_cents: 6.0,
        }),
        cutoff_hz: 9_000.0,
        amp_env: env(0.002, 2.0, 0.2, 0.5),
        gain: 0.209,
        ..BASE
    },
    SynthPreset {
        name: "Lo-fi Keys",
        kind: Kind::Keys,
        engine: Engine::Fm(Fm {
            algorithm: 1,
            ratios: [1.0, 2.0, 1.0],
            levels: [1.0, 0.3, 0.0],
            amount: 1.2,
            decay: 0.8,
            feedback: 0.05,
            stereo_detune_cents: 8.0,
        }),
        cutoff_hz: 2_500.0,
        amp_env: env(0.003, 1.2, 0.3, 0.4),
        drive: 0.4,
        gain: 0.246,
        ..BASE
    },
    SynthPreset {
        name: "Clav",
        kind: Kind::Keys,
        engine: Engine::Analog(Analog {
            osc1: Wave::Pulse,
            osc2_semitones: 12.0,
            osc_mix: 0.25,
            pulse_width: 0.25,
            ..BASE_ANALOG
        }),
        filter_type: FilterType::Bp,
        cutoff_hz: 1_500.0,
        resonance: 1.0,
        filter_env_hz: 2_000.0,
        filter_env: env(0.001, 0.15, 0.1, 0.1),
        // A held clav keeps a little tone after the pluck, as the real one does.
        amp_env: env(0.001, 0.6, 0.25, 0.1),
        gain: 0.7,
        ..BASE
    },
    SynthPreset {
        name: "Bell Keys",
        kind: Kind::Keys,
        engine: Engine::Fm(Fm {
            algorithm: 5,
            ratios: [1.0, 2.0, 7.0],
            levels: [0.8, 0.6, 0.6],
            amount: 1.6,
            decay: 0.9,
            feedback: 0.05,
            stereo_detune_cents: 5.0,
        }),
        cutoff_hz: 10_000.0,
        amp_env: env(0.002, 2.5, 0.15, 0.8),
        gain: 0.207,
        ..BASE
    },
    SynthPreset {
        name: "House Piano",
        kind: Kind::Keys,
        // The bright, percussive '90s house piano (as on the Korg M1): a struck FM tone with a
        // metallic edge that dies away fast.
        engine: Engine::Fm(Fm {
            algorithm: 5,
            ratios: [1.0, 1.0, 4.0],
            levels: [1.0, 0.8, 0.6],
            amount: 2.2,
            decay: 0.35,
            feedback: 0.1,
            stereo_detune_cents: 3.0,
            ..BASE_FM
        }),
        cutoff_hz: 9_000.0,
        amp_env: env(0.001, 1.2, 0.2, 0.35),
        gain: 0.233,
        ..BASE
    },
    // Organ
    SynthPreset {
        name: "Organ",
        kind: Kind::Organ,
        engine: Engine::Analog(Analog {
            osc1: Wave::Sine,
            osc2: Wave::Sine,
            osc2_semitones: 12.0,
            osc_mix: 0.4,
            sub_level: 0.5,
            width: 0.25,
            ..BASE_ANALOG
        }),
        cutoff_hz: 6_000.0,
        amp_env: env(0.01, 0.1, 1.0, 0.08),
        gain: 0.123,
        ..BASE
    },
    SynthPreset {
        name: "House Organ",
        kind: Kind::Organ,
        // Three drawbar-like carriers (1, 2 and 3), with a quick click of brightness on op 3.
        engine: Engine::Fm(Fm {
            algorithm: 7,
            ratios: [2.0, 4.0, 1.0],
            levels: [0.7, 0.5, 0.8],
            amount: 1.0,
            decay: 0.15,
            feedback: 0.25,
            stereo_detune_cents: 0.0,
        }),
        cutoff_hz: 7_000.0,
        amp_env: env(0.003, 0.3, 0.85, 0.1),
        gain: 0.114,
        ..BASE
    },
    // Pad
    SynthPreset {
        name: "Warm Pad",
        kind: Kind::Pad,
        engine: Engine::Analog(Analog {
            osc2_detune_cents: 12.0,
            osc_mix: 0.5,
            unison: 3,
            unison_detune_cents: 18.0,
            width: 0.7,
            ..BASE_ANALOG
        }),
        cutoff_hz: 900.0,
        resonance: 0.8,
        filter_env_hz: 600.0,
        filter_env: env(0.6, 1.0, 0.4, 1.0),
        amp_env: env(0.35, 0.5, 0.85, 1.2),
        gain: 0.281,
        ..BASE
    },
    SynthPreset {
        name: "Strings",
        kind: Kind::Pad,
        engine: Engine::Analog(Analog {
            osc2_detune_cents: 18.0,
            osc_mix: 0.5,
            unison: 4,
            unison_detune_cents: 22.0,
            width: 0.8,
            ..BASE_ANALOG
        }),
        cutoff_hz: 2_500.0,
        amp_env: env(0.5, 0.5, 0.9, 1.0),
        gain: 0.341,
        ..BASE
    },
    SynthPreset {
        name: "Supersaw Pad",
        kind: Kind::Pad,
        engine: Engine::Analog(Analog {
            osc2_semitones: 12.0,
            osc_mix: 0.3,
            unison: 7,
            unison_detune_cents: 35.0,
            width: 1.0,
            ..BASE_ANALOG
        }),
        cutoff_hz: 3_000.0,
        resonance: 0.8,
        filter_env_hz: 1_500.0,
        filter_env: env(0.8, 1.5, 0.5, 1.5),
        amp_env: env(0.3, 0.5, 0.9, 1.5),
        gain: 0.289,
        ..BASE
    },
    SynthPreset {
        name: "Wide Pad",
        kind: Kind::Pad,
        // Soft triangles with a detuned saw an octave up and a breath of noise, spread wide.
        engine: Engine::Analog(Analog {
            osc1: Wave::Triangle,
            osc2_semitones: 12.0,
            osc2_detune_cents: 7.0,
            osc_mix: 0.35,
            noise_level: 0.03,
            unison: 3,
            unison_detune_cents: 20.0,
            width: 1.0,
            ..BASE_ANALOG
        }),
        cutoff_hz: 2_200.0,
        filter_env_hz: 800.0,
        filter_env: env(1.0, 2.0, 0.6, 2.0),
        amp_env: env(0.4, 1.0, 0.9, 2.0),
        gain: 0.315,
        ..BASE
    },
    SynthPreset {
        name: "Glass Pad",
        kind: Kind::Pad,
        engine: Engine::Fm(Fm {
            algorithm: 3,
            ratios: [1.0, 3.0, 7.0],
            levels: [0.6, 0.4, 0.3],
            amount: 0.8,
            decay: 2.0,
            feedback: 0.05,
            stereo_detune_cents: 10.0,
        }),
        cutoff_hz: 8_000.0,
        amp_env: env(0.5, 1.0, 0.85, 1.8),
        gain: 0.316,
        ..BASE
    },
    SynthPreset {
        name: "PWM Strings",
        kind: Kind::Pad,
        // After '80s string machines and Juno strings: pulses whose width moves slowly on its own.
        engine: Engine::Analog(Analog {
            osc1: Wave::Pulse,
            osc2: Wave::Pulse,
            osc2_detune_cents: 6.0,
            osc_mix: 0.5,
            pulse_width: 0.4,
            pwm: Pwm { rate_hz: 0.8, depth: 0.3 },
            unison: 3,
            unison_detune_cents: 12.0,
            width: 0.8,
            ..BASE_ANALOG
        }),
        cutoff_hz: 3_500.0,
        amp_env: env(0.3, 0.5, 0.9, 0.8),
        gain: 0.181,
        ..BASE
    },
    SynthPreset {
        name: "Dusty Pad",
        kind: Kind::Pad,
        // A lo-fi pad: dark, detuned saws with a little hiss and grit.
        engine: Engine::Analog(Analog {
            osc2_detune_cents: 12.0,
            osc_mix: 0.5,
            noise_level: 0.05,
            unison: 3,
            unison_detune_cents: 15.0,
            width: 0.7,
            ..BASE_ANALOG
        }),
        cutoff_hz: 900.0,
        amp_env: env(0.4, 0.6, 0.8, 1.0),
        drive: 0.25,
        gain: 0.337,
        ..BASE
    },
    // Lead
    SynthPreset {
        name: "Saw Lead",
        kind: Kind::Lead,
        // Two saws, three copies, through a steep filter that snaps open on every note and falls
        // back fast, with a little drive: the punch of a classic mono lead.
        engine: Engine::Analog(Analog {
            osc2_detune_cents: 7.0,
            osc_mix: 0.5,
            unison: 3,
            unison_detune_cents: 10.0,
            width: 0.4,
            ..BASE_ANALOG
        }),
        filter_type: FilterType::Lp24,
        cutoff_hz: 900.0,
        resonance: 1.5,
        filter_env_hz: 3_500.0,
        filter_env: env(0.005, 0.3, 0.25, 0.2),
        amp_env: env(0.003, 0.2, 0.8, 0.15),
        drive: 0.3,
        glide: 0.05,
        gain: 0.181,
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
        gain: 0.139,
        ..BASE
    },
    SynthPreset {
        name: "Soft Sine",
        kind: Kind::Lead,
        engine: Engine::Analog(Analog { osc1: Wave::Sine, osc2: Wave::Triangle, osc_mix: 0.2, ..BASE_ANALOG }),
        cutoff_hz: 5_000.0,
        amp_env: env(0.05, 0.2, 0.9, 0.4),
        glide: 0.08,
        gain: 0.172,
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
        gain: 0.155,
        ..BASE
    },
    SynthPreset {
        name: "Supersaw Lead",
        kind: Kind::Lead,
        engine: Engine::Analog(Analog {
            osc2_semitones: 12.0,
            osc_mix: 0.25,
            unison: 7,
            unison_detune_cents: 25.0,
            width: 0.8,
            ..BASE_ANALOG
        }),
        cutoff_hz: 5_000.0,
        resonance: 0.9,
        amp_env: env(0.005, 0.3, 0.85, 0.3),
        glide: 0.03,
        gain: 0.298,
        ..BASE
    },
    SynthPreset {
        name: "PWM Lead",
        kind: Kind::Lead,
        // Two narrow-ish pulses a few cents apart; set LFO → Shape for the classic wobble.
        engine: Engine::Analog(Analog {
            osc1: Wave::Pulse,
            osc2: Wave::Pulse,
            osc2_detune_cents: 6.0,
            osc_mix: 0.4,
            pulse_width: 0.35,
            ..BASE_ANALOG
        }),
        cutoff_hz: 3_500.0,
        resonance: 1.0,
        filter_env_hz: 1_500.0,
        filter_env: env(0.01, 0.4, 0.4, 0.3),
        amp_env: env(0.01, 0.2, 0.85, 0.25),
        glide: 0.04,
        gain: 0.145,
        ..BASE
    },
    SynthPreset {
        name: "Mini Lead",
        kind: Kind::Lead,
        // After the Minimoog: a saw over a saw an octave down, a resonant ladder-style filter that
        // snaps open, and the mixer's overdrive.
        engine: Engine::Analog(Analog { osc2_semitones: -12.0, osc2_detune_cents: 5.0, osc_mix: 0.4, ..BASE_ANALOG }),
        filter_type: FilterType::Lp24,
        cutoff_hz: 700.0,
        resonance: 2.0,
        filter_env_hz: 3_000.0,
        filter_env: env(0.005, 0.25, 0.1, 0.2),
        amp_env: env(0.003, 0.2, 0.85, 0.15),
        drive: 0.35,
        glide: 0.06,
        gain: 0.155,
        ..BASE
    },
    SynthPreset {
        name: "Sync Lead",
        kind: Kind::Lead,
        // After the Prophet-5 sync lead: osc 2 synced to osc 1 a fifth up, swept up an octave by
        // the envelope. Shape moves the synced pitch.
        engine: Engine::Analog(Analog {
            osc2_semitones: 7.0,
            sync: true,
            osc2_env_semitones: 12.0,
            osc_mix: 0.7,
            unison: 2,
            unison_detune_cents: 6.0,
            width: 0.3,
            ..BASE_ANALOG
        }),
        filter_type: FilterType::Lp24,
        cutoff_hz: 2_500.0,
        resonance: 1.0,
        filter_env_hz: 2_000.0,
        filter_env: env(0.01, 0.5, 0.3, 0.3),
        amp_env: env(0.005, 0.2, 0.85, 0.2),
        drive: 0.2,
        glide: 0.03,
        gain: 0.167,
        ..BASE
    },
    SynthPreset {
        name: "Hoover Lead",
        kind: Kind::Lead,
        // After the Alpha Juno "hoover": a swirling pulse and saw, seven wide copies, falling an
        // octave into every note.
        engine: Engine::Analog(Analog {
            osc1: Wave::Pulse,
            osc_mix: 0.4,
            pwm: Pwm { rate_hz: 5.0, depth: 0.35 },
            unison: 7,
            unison_detune_cents: 18.0,
            width: 1.0,
            ..BASE_ANALOG
        }),
        filter_type: FilterType::Lp24,
        cutoff_hz: 2_500.0,
        resonance: 0.8,
        filter_env_hz: 1_500.0,
        filter_env: env(0.01, 0.2, 0.6, 0.15),
        amp_env: env(0.005, 0.2, 1.0, 0.1),
        drive: 0.35,
        pitch_drop: PitchDrop { semitones: 12.0, time: 0.12 },
        glide: 0.05,
        gain: 0.159,
        ..BASE
    },
    SynthPreset {
        name: "101 Lead",
        kind: Kind::Lead,
        // After the SH-101: its one oscillator's pulse and saw mixed, a square sub an octave down,
        // and a resonant filter that snaps open. Shape is the pulse width.
        engine: Engine::Analog(Analog {
            osc1: Wave::Pulse,
            osc_mix: 0.3,
            sub_level: 0.5,
            sub_wave: Wave::Square,
            ..BASE_ANALOG
        }),
        filter_type: FilterType::Lp24,
        cutoff_hz: 1_000.0,
        resonance: 2.5,
        filter_env_hz: 3_000.0,
        filter_env: env(0.003, 0.2, 0.05, 0.15),
        amp_env: env(0.003, 0.15, 0.8, 0.12),
        drive: 0.3,
        glide: 0.03,
        gain: 0.121,
        ..BASE
    },
    SynthPreset {
        name: "G-Funk Lead",
        kind: Kind::Lead,
        // The West-Coast hip-hop whistle: a saw rounded out by a sine, through a dark, very
        // resonant filter with a quick "wow", and a long glide between notes.
        engine: Engine::Analog(Analog { osc2: Wave::Sine, osc_mix: 0.3, ..BASE_ANALOG }),
        filter_type: FilterType::Lp24,
        cutoff_hz: 500.0,
        resonance: 3.5,
        filter_env_hz: 3_000.0,
        filter_env: env(0.005, 0.12, 0.2, 0.1),
        amp_env: env(0.002, 0.2, 0.9, 0.12),
        drive: 0.4,
        glide: 0.12,
        gain: 0.177,
        ..BASE
    },
    SynthPreset {
        name: "Brass Lead",
        kind: Kind::Lead,
        // After Prophet and Oberheim brass: saw and pulse whose filter swells open over 50 ms.
        engine: Engine::Analog(Analog {
            osc2: Wave::Pulse,
            pulse_width: 0.4,
            osc2_detune_cents: 6.0,
            osc_mix: 0.5,
            unison: 3,
            unison_detune_cents: 8.0,
            width: 0.4,
            ..BASE_ANALOG
        }),
        filter_type: FilterType::Lp24,
        cutoff_hz: 1_000.0,
        resonance: 0.9,
        filter_env_hz: 2_500.0,
        filter_env: env(0.05, 0.6, 0.5, 0.4),
        amp_env: env(0.02, 0.3, 0.85, 0.3),
        drive: 0.15,
        glide: 0.03,
        gain: 0.134,
        ..BASE
    },
    SynthPreset {
        name: "Trap Lead",
        kind: Kind::Lead,
        // A modern trap lead: five copies of detuned saws, a dirty pluck of a filter, and a quick
        // drop into each note.
        engine: Engine::Analog(Analog {
            osc2_detune_cents: 9.0,
            osc_mix: 0.5,
            unison: 5,
            unison_detune_cents: 14.0,
            width: 0.7,
            ..BASE_ANALOG
        }),
        filter_type: FilterType::Lp24,
        cutoff_hz: 600.0,
        resonance: 1.8,
        filter_env_hz: 4_500.0,
        filter_env: env(0.001, 0.15, 0.0, 0.1),
        amp_env: env(0.002, 0.25, 0.6, 0.12),
        drive: 0.5,
        pitch_drop: PitchDrop { semitones: 5.0, time: 0.05 },
        glide: 0.03,
        gain: 0.217,
        ..BASE
    },
    // Pluck & Bell
    SynthPreset {
        name: "Pluck",
        kind: Kind::PluckBell,
        // A saw with a quieter saw an octave up: the two reinforce each other, so nothing that
        // shifts them apart (Detune, Width, the Shape knob) can make the note jump in level.
        engine: Engine::Analog(Analog { osc2_semitones: 12.0, osc_mix: 0.3, ..BASE_ANALOG }),
        cutoff_hz: 400.0,
        resonance: 1.2,
        filter_env_hz: 4_000.0,
        filter_env: env(0.001, 0.25, 0.0, 0.2),
        amp_env: env(0.002, 0.8, 0.0, 0.3),
        gain: 0.3,
        ..BASE
    },
    SynthPreset {
        name: "Music Box",
        kind: Kind::PluckBell,
        engine: Engine::Fm(Fm {
            ratios: [4.0, 1.0, 1.0],
            levels: [0.7, 0.0, 0.0],
            amount: 1.2,
            decay: 0.3,
            stereo_detune_cents: 3.0,
            ..BASE_FM
        }),
        cutoff_hz: 12_000.0,
        amp_env: env(0.001, 0.9, 0.0, 0.6),
        gain: 0.3,
        ..BASE
    },
    SynthPreset {
        name: "Big Bell",
        kind: Kind::PluckBell,
        // Inharmonic ratios ring like a struck bell; op 3 adds a low hum.
        engine: Engine::Fm(Fm {
            algorithm: 5,
            ratios: [3.5, 0.5, 1.41],
            levels: [1.0, 0.5, 0.8],
            amount: 2.0,
            decay: 1.5,
            feedback: 0.1,
            stereo_detune_cents: 4.0,
        }),
        cutoff_hz: 10_000.0,
        amp_env: env(0.001, 4.0, 0.0, 2.5),
        gain: 0.198,
        ..BASE
    },
    // Stab
    SynthPreset {
        name: "Rave Stab",
        kind: Kind::Stab,
        engine: Engine::Analog(Analog {
            osc2: Wave::Square,
            osc2_semitones: 12.0,
            osc_mix: 0.3,
            unison: 5,
            unison_detune_cents: 30.0,
            width: 0.7,
            ..BASE_ANALOG
        }),
        cutoff_hz: 1_800.0,
        resonance: 1.5,
        filter_env_hz: 3_000.0,
        filter_env: env(0.001, 0.25, 0.1, 0.2),
        amp_env: env(0.001, 0.5, 0.15, 0.25),
        drive: 0.2,
        gain: 0.41,
        ..BASE
    },
    SynthPreset {
        name: "Brass Stab",
        kind: Kind::Stab,
        engine: Engine::Fm(Fm {
            levels: [1.0, 0.4, 0.0],
            amount: 2.5,
            decay: 0.25,
            feedback: 0.35,
            stereo_detune_cents: 6.0,
            ..BASE_FM
        }),
        cutoff_hz: 5_000.0,
        amp_env: env(0.02, 0.35, 0.3, 0.2),
        gain: 0.55,
        ..BASE
    },
    SynthPreset {
        name: "Sync Stab",
        kind: Kind::Stab,
        // A short, tearing sync chord: osc 2 synced and swept down from high up as the stab dies.
        engine: Engine::Analog(Analog {
            osc2_semitones: 10.0,
            sync: true,
            osc2_env_semitones: 14.0,
            osc_mix: 0.7,
            unison: 3,
            unison_detune_cents: 10.0,
            width: 0.6,
            ..BASE_ANALOG
        }),
        filter_type: FilterType::Lp24,
        cutoff_hz: 1_800.0,
        resonance: 1.0,
        filter_env_hz: 4_000.0,
        filter_env: env(0.001, 0.15, 0.0, 0.15),
        amp_env: env(0.002, 0.5, 0.3, 0.2),
        drive: 0.25,
        gain: 0.38,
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
    fn library_holds_every_sound_by_kind() {
        let names: Vec<_> = library().iter().map(|p| p.name).collect();
        assert_eq!(
            names,
            [
                "Sub Bass", "Acid Bass", "Pluck Bass", "FM Bass", "Reese Bass", "Fat Bass", "808 Bass", "101 Bass",
                "E-Piano", "Tine Keys", "Lo-fi Keys", "Clav", "Bell Keys", "House Piano", "Organ", "House Organ",
                "Warm Pad", "Strings", "Supersaw Pad", "Wide Pad", "Glass Pad", "PWM Strings", "Dusty Pad",
                "Saw Lead", "Square Lead", "Soft Sine", "Acid Lead", "Supersaw Lead", "PWM Lead", "Mini Lead",
                "Sync Lead", "Hoover Lead", "101 Lead", "G-Funk Lead", "Brass Lead", "Trap Lead", "Pluck",
                "Music Box", "Big Bell", "Rave Stab", "Brass Stab", "Sync Stab",
            ]
        );
    }

    #[test]
    fn named_features_are_present() {
        let s = |n: &str| library().iter().find(|p| p.name == n).unwrap();
        let analog = |n: &str| match s(n).engine {
            Engine::Analog(a) => a,
            _ => panic!("{n} is not analog"),
        };
        let fm = |n: &str| match s(n).engine {
            Engine::Fm(f) => f,
            _ => panic!("{n} is not FM"),
        };
        assert!(analog("Reese Bass").unison >= 3 && s("Reese Bass").filter_type == FilterType::Lp24);
        assert!(s("Fat Bass").filter_type == FilterType::Lp24 && s("Fat Bass").drive > 0.0);
        assert!(s("808 Bass").pitch_drop.semitones > 0.0 && s("808 Bass").drive > 0.0);
        assert!(fm("Lo-fi Keys").amount > 0.0 && s("Lo-fi Keys").drive > 0.0);
        let clav = analog("Clav");
        assert!((clav.osc1 == Wave::Pulse || clav.osc2 == Wave::Pulse) && s("Clav").filter_type == FilterType::Bp);
        assert!(analog("Supersaw Pad").unison >= 5 && analog("Supersaw Lead").unison >= 5 && analog("Rave Stab").unison >= 3);
        let pwm = analog("PWM Lead");
        assert!(pwm.osc1 == Wave::Pulse || pwm.osc2 == Wave::Pulse);
        assert!(fm("Glass Pad").stereo_detune_cents > 0.0);
        assert!(analog("101 Bass").sub_wave == Wave::Square && analog("PWM Strings").pwm.depth > 0.0);
        assert!(analog("Sync Stab").sync);
        for n in ["FM Bass", "E-Piano", "Tine Keys", "Bell Keys", "House Piano", "House Organ", "Music Box", "Big Bell", "Brass Stab"] {
            fm(n);
        }
        for p in library() {
            match p.engine {
                Engine::Analog(a) => {
                    assert!((1..=7).contains(&a.unison) && (0.05..=0.95).contains(&a.pulse_width), "{}", p.name)
                }
                Engine::Fm(f) => assert!((1..=8).contains(&f.algorithm), "{}", p.name),
            }
        }
    }

    #[test]
    fn shape_on_a_sync_sound_moves_osc2_pitch() {
        let e = Engine::Analog(Analog { osc1: Wave::Pulse, sync: true, osc2_semitones: 7.0, ..BASE_ANALOG });
        assert!((e.shape() - 7.0 / SYNC_TOP_SEMITONES).abs() < 1e-6);
        let Engine::Analog(top) = e.with_shape(1.0) else { panic!("analog") };
        assert_eq!((top.osc2_semitones, top.pulse_width), (SYNC_TOP_SEMITONES, 0.5));
        let Engine::Analog(back) = e.with_shape(e.shape()) else { panic!("analog") };
        assert!((back.osc2_semitones - 7.0).abs() < 1e-4);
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
        assert_eq!(kinds, [Kind::Bass, Kind::Keys, Kind::Organ, Kind::Pad, Kind::Lead, Kind::PluckBell, Kind::Stab]);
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
