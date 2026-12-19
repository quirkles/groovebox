//! The track panel's pages (Sound, Env, LFO, Insert, Sends) and the knobs on each, as tables.

use crate::audio::synth::EngineKind;
use crate::project::{InsertType, TrackId, TrackParams};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Page {
    #[default]
    Sound,
    Env,
    Lfo,
    Insert,
    Sends,
}

impl Page {
    pub fn name(self) -> &'static str {
        match self {
            Page::Sound => "Sound",
            Page::Env => "Env",
            Page::Lfo => "LFO",
            Page::Insert => "Insert",
            Page::Sends => "Sends",
        }
    }

    /// For the snapshot hook: "sound", "env", "lfo", "insert" or "sends".
    pub fn from_name(name: &str) -> Option<Page> {
        [Page::Sound, Page::Env, Page::Lfo, Page::Insert, Page::Sends].into_iter().find(|p| p.name().eq_ignore_ascii_case(name))
    }
}

/// One knob: its label, hover hint, range, and the setting it turns.
pub struct KnobSpec {
    pub label: &'static str,
    pub hint: &'static str,
    pub min: f32,
    pub max: f32,
    pub field: fn(&mut TrackParams) -> &mut f32,
}

pub const LFO_RATE: KnobSpec = KnobSpec {
    label: "Rate",
    hint: "LFO speed, from a slow wobble to a fast flutter. Only used when Sync is Off.",
    min: 0.0,
    max: 1.0,
    field: |p| &mut p.lfo_rate,
};

pub const INSERT_MIX: KnobSpec = KnobSpec {
    label: "Mix",
    hint: "How much of the effect you hear. Left: none. Right: all effect.",
    min: 0.0,
    max: 1.0,
    field: |p| &mut p.insert_mix,
};

const fn unit(label: &'static str, hint: &'static str, field: fn(&mut TrackParams) -> &mut f32) -> KnobSpec {
    KnobSpec { label, hint, min: 0.0, max: 1.0, field }
}

const fn bipolar(label: &'static str, hint: &'static str, field: fn(&mut TrackParams) -> &mut f32) -> KnobSpec {
    KnobSpec { label, hint, min: -1.0, max: 1.0, field }
}

const VOLUME: KnobSpec = unit("Volume", "How loud this track is.", |p| &mut p.volume);
const FILTER: KnobSpec =
    bipolar("Filter", "Left: low-pass (darker). Right: high-pass (thinner). Centre: off.", |p| &mut p.filter);

const SOUND_SYNTH: &[&[KnobSpec]] = &[&[
    VOLUME,
    FILTER,
    unit("Cutoff", "How bright the synth's own filter is. Left: darker. Right: brighter. Centre: as the preset is.", |p| {
        &mut p.cutoff
    }),
    unit("Resonance", "Adds a ringing peak at the cutoff. Makes sweeps and wobbles sharper.", |p| &mut p.resonance),
]];

const SOUND_DRUMS: &[&[KnobSpec]] = &[&[
    VOLUME,
    FILTER,
    unit("Tune", "Pitch of the drum sounds.", |p| &mut p.tune),
    unit("Decay", "How long each drum hit rings.", |p| &mut p.decay),
]];

const ENV: &[&[KnobSpec]] = &[
    &[
        unit("Attack", "How quickly a note fades in. Left: instant. Right: a slow swell.", |p| &mut p.attack),
        unit("Decay", "How quickly a note falls from its peak to the sustain level.", |p| &mut p.decay),
        unit("Sustain", "The level a held note settles at.", |p| &mut p.sustain),
        unit("Release", "How long a note rings on after you let go.", |p| &mut p.release),
    ],
    &[
        bipolar("Env → Filter", "Each note opens the filter (right) or closes it (left), then settles.", |p| {
            &mut p.env_filter
        }),
        bipolar("Env → Pitch", "Each note bends the pitch up (right) or down (left), then settles.", |p| {
            &mut p.env_pitch
        }),
        bipolar("Env → Shape", "Each note pushes the sound's Shape one way, then it settles.", |p| &mut p.env_shape),
    ],
];

const LFO: &[&[KnobSpec]] = &[&[
    unit("→ Pitch", "Vibrato: the LFO wobbles the pitch.", |p| &mut p.lfo_pitch),
    unit("→ Filter", "The LFO sweeps the filter up and down: wah and wobble.", |p| &mut p.lfo_filter),
    unit("→ Volume", "Tremolo: the LFO pulses the volume.", |p| &mut p.lfo_volume),
    unit("→ Shape", "The LFO moves the sound's Shape: pulse-width wobble, brightness sweeps.", |p| &mut p.lfo_shape),
]];

const SENDS: &[&[KnobSpec]] = &[&[
    bipolar("Pan", "Where the track sits: left, centre or right.", |p| &mut p.pan),
    unit("Chorus", "How much goes to the chorus: thicker and wider.", |p| &mut p.chorus),
    unit("Delay", "How much goes to the echo.", |p| &mut p.delay),
    unit("Reverb", "How much goes to the room.", |p| &mut p.reverb),
]];

pub fn pages_for(track: TrackId) -> &'static [Page] {
    if track.is_synth() {
        &[Page::Sound, Page::Env, Page::Lfo, Page::Insert, Page::Sends]
    } else {
        &[Page::Sound, Page::Insert, Page::Sends]
    }
}

/// The knob rows of a page. The LFO page's Rate knob and combos, and the Insert page's
/// type-dependent knobs, are laid out by the panel itself.
pub fn knob_rows(page: Page, track: TrackId) -> &'static [&'static [KnobSpec]] {
    match page {
        Page::Sound if track.is_synth() => SOUND_SYNTH,
        Page::Sound => SOUND_DRUMS,
        Page::Env => ENV,
        Page::Lfo => LFO,
        Page::Insert => &[],
        Page::Sends => SENDS,
    }
}

/// Labels and hints for a sound's three engine knobs, which depend on its engine.
pub fn engine_labels(kind: EngineKind) -> [(&'static str, &'static str); 3] {
    match kind {
        EngineKind::Analog => [
            (
                "Shape",
                "The tone's shape: pulse width on pulse sounds, the synced oscillator's pitch on sync \
                 sounds, otherwise the blend of the two oscillators.",
            ),
            (
                "Detune",
                "How far apart the oscillators are tuned. Right: thicker and more chorused. On a sound \
                 without unison, left tunes the second oscillator flat instead of sharp.",
            ),
            ("Width", "How far the sound spreads across left and right."),
        ],
        EngineKind::Fm => [
            ("Shape", "How hard the FM operators push each other. Right: brighter and more biting."),
            ("Ratio", "Left: mellow. Right: bell-like and metallic."),
            ("Feedback", "Adds grit and buzz to the tone."),
        ],
    }
}

/// Labels and hints for knobs A, B and C of an insert type; None for Off.
pub fn insert_labels(kind: InsertType) -> Option<[(&'static str, &'static str); 3]> {
    use InsertType::*;
    match kind {
        Off => None,
        Soft | Hard | Fold | Fuzz => Some([
            ("Drive", "How hard the sound is pushed: more grit."),
            ("Tone", "Left: darker. Right: brighter."),
            ("Level", "How loud the effect comes out."),
        ]),
        Crush => Some([
            ("Bits", "Fewer bits: grainier and harsher."),
            ("Rate", "A lower sample rate: metallic and lo-fi."),
            ("Low-pass", "Left: darker. Right: open."),
        ]),
        Phaser | Flanger | Chorus => Some([
            ("Rate", "How fast the effect sweeps."),
            ("Depth", "How far it sweeps."),
            ("Feedback", "Makes the effect stronger and more ringing."),
        ]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::Project;
    use TrackId::{Chords, Drums, Lead};

    fn all_specs() -> Vec<&'static KnobSpec> {
        let mut specs = vec![&LFO_RATE, &INSERT_MIX];
        for track in TrackId::ALL {
            for &page in pages_for(track) {
                specs.extend(knob_rows(page, track).iter().flat_map(|row| row.iter()));
            }
        }
        specs
    }

    #[test]
    fn synth_tracks_have_all_pages() {
        for t in [Chords, Lead, TrackId::Bass] {
            assert_eq!(pages_for(t), [Page::Sound, Page::Env, Page::Lfo, Page::Insert, Page::Sends]);
        }
    }

    #[test]
    fn drums_skip_env_and_lfo() {
        assert_eq!(pages_for(Drums), [Page::Sound, Page::Insert, Page::Sends]);
    }

    #[test]
    fn page_names_round_trip() {
        for page in [Page::Sound, Page::Env, Page::Lfo, Page::Insert, Page::Sends] {
            assert_eq!(Page::from_name(&page.name().to_lowercase()), Some(page));
        }
        assert_eq!(Page::Lfo.name(), "LFO");
    }

    #[test]
    fn every_knob_has_a_hint() {
        for spec in all_specs() {
            assert!(!spec.hint.is_empty(), "{}", spec.label);
        }
        assert_eq!(insert_labels(InsertType::Off), None);
        for kind in InsertType::ALL.into_iter().skip(1) {
            let labels = insert_labels(kind).unwrap();
            assert!(labels.iter().all(|(l, h)| !l.is_empty() && !h.is_empty()), "{kind:?}");
        }
    }

    #[test]
    fn rows_hold_at_most_four_knobs() {
        for track in TrackId::ALL {
            for &page in pages_for(track) {
                assert!(knob_rows(page, track).iter().all(|row| row.len() <= 4), "{page:?}");
            }
        }
    }

    #[test]
    fn defaults_sit_inside_knob_ranges() {
        let bipolar = ["Filter", "Env → Filter", "Env → Pitch", "Env → Shape", "Pan"];
        let project = Project::default();
        for spec in all_specs() {
            let expected = if bipolar.contains(&spec.label) { (-1.0, 1.0) } else { (0.0, 1.0) };
            assert_eq!((spec.min, spec.max), expected, "{}", spec.label);
            for track in TrackId::ALL {
                let mut params = project.track(track).params;
                let v = *(spec.field)(&mut params);
                assert!((spec.min..=spec.max).contains(&v), "{} = {v}", spec.label);
            }
        }
    }

    #[test]
    fn insert_labels_follow_the_type() {
        let names = |k| insert_labels(k).unwrap().map(|(l, _)| l);
        assert_eq!(names(InsertType::Fuzz), ["Drive", "Tone", "Level"]);
        assert_eq!(names(InsertType::Crush), ["Bits", "Rate", "Low-pass"]);
        assert_eq!(names(InsertType::Chorus), ["Rate", "Depth", "Feedback"]);
    }

    #[test]
    fn sends_page_starts_with_pan() {
        let first = &knob_rows(Page::Sends, TrackId::Lead)[0][0];
        assert_eq!((first.label, first.min, first.max), ("Pan", -1.0, 1.0));
    }

    #[test]
    fn engine_labels_follow_the_engine() {
        let names = |k| engine_labels(k).map(|(l, _)| l);
        assert_eq!(names(EngineKind::Analog), ["Shape", "Detune", "Width"]);
        assert!(engine_labels(EngineKind::Analog)[0].1.contains("sync"));
        assert_eq!(names(EngineKind::Fm), ["Shape", "Ratio", "Feedback"]);
        assert!(engine_labels(EngineKind::Analog).iter().chain(&engine_labels(EngineKind::Fm)).all(|(_, h)| !h.is_empty()));
    }

    #[test]
    fn env_and_lfo_pages_can_move_shape() {
        let labels = |page| {
            knob_rows(page, TrackId::Lead).iter().map(|r| r.iter().map(|k| k.label).collect::<Vec<_>>()).collect::<Vec<_>>()
        };
        assert_eq!(labels(Page::Env)[1], ["Env → Filter", "Env → Pitch", "Env → Shape"]);
        assert_eq!(labels(Page::Lfo)[0], ["→ Pitch", "→ Filter", "→ Volume", "→ Shape"]);
    }
}
