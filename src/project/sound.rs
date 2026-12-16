//! The choices behind the sound-shaping controls: LFO sync, wave and trigger, and the insert effect.
//!
//! Each enum's first variant is its default, and also what an unknown name in a file loads as.
//! (serde's `#[serde(other)]` only works on a last variant, hence `by_name`.)

use std::fmt::Debug;

use serde::{Deserialize, Deserializer, Serialize};

use crate::music::timing::{TICKS_PER_BAR, TICKS_PER_QUARTER};

/// How the LFO's speed is set: its own rate (Off) or a note length at the song's tempo.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub enum LfoSync {
    #[default]
    Off,
    Bars4,
    Bars2,
    Bar1,
    Half,
    Quarter,
    Eighth,
    EighthTriplet,
    Sixteenth,
    SixteenthTriplet,
    ThirtySecond,
}

impl LfoSync {
    pub const ALL: [LfoSync; 11] = [
        LfoSync::Off,
        LfoSync::Bars4,
        LfoSync::Bars2,
        LfoSync::Bar1,
        LfoSync::Half,
        LfoSync::Quarter,
        LfoSync::Eighth,
        LfoSync::EighthTriplet,
        LfoSync::Sixteenth,
        LfoSync::SixteenthTriplet,
        LfoSync::ThirtySecond,
    ];

    pub fn name(self) -> &'static str {
        match self {
            LfoSync::Off => "Off",
            LfoSync::Bars4 => "4 bars",
            LfoSync::Bars2 => "2 bars",
            LfoSync::Bar1 => "1 bar",
            LfoSync::Half => "1/2",
            LfoSync::Quarter => "1/4",
            LfoSync::Eighth => "1/8",
            LfoSync::EighthTriplet => "1/8T",
            LfoSync::Sixteenth => "1/16",
            LfoSync::SixteenthTriplet => "1/16T",
            LfoSync::ThirtySecond => "1/32",
        }
    }

    /// One LFO cycle, in ticks. None when the LFO runs at its own rate.
    pub fn ticks(self) -> Option<u32> {
        let q = TICKS_PER_QUARTER;
        match self {
            LfoSync::Off => None,
            LfoSync::Bars4 => Some(4 * TICKS_PER_BAR),
            LfoSync::Bars2 => Some(2 * TICKS_PER_BAR),
            LfoSync::Bar1 => Some(TICKS_PER_BAR),
            LfoSync::Half => Some(2 * q),
            LfoSync::Quarter => Some(q),
            LfoSync::Eighth => Some(q / 2),
            LfoSync::EighthTriplet => Some(q / 3),
            LfoSync::Sixteenth => Some(q / 4),
            LfoSync::SixteenthTriplet => Some(q / 6),
            LfoSync::ThirtySecond => Some(q / 8),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub enum LfoWave {
    #[default]
    Sine,
    Triangle,
    Saw,
    Square,
    /// Sample and hold: a new random level each cycle.
    SampleHold,
}

impl LfoWave {
    pub const ALL: [LfoWave; 5] = [LfoWave::Sine, LfoWave::Triangle, LfoWave::Saw, LfoWave::Square, LfoWave::SampleHold];

    pub fn name(self) -> &'static str {
        match self {
            LfoWave::Sine => "Sine",
            LfoWave::Triangle => "Triangle",
            LfoWave::Saw => "Saw",
            LfoWave::Square => "Square",
            LfoWave::SampleHold => "S&H",
        }
    }
}

/// Free: the LFO keeps running. Note: it starts again when you play after letting go of every key.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub enum LfoTrigger {
    #[default]
    Free,
    Note,
}

impl LfoTrigger {
    pub const ALL: [LfoTrigger; 2] = [LfoTrigger::Free, LfoTrigger::Note];

    pub fn name(self) -> &'static str {
        match self {
            LfoTrigger::Free => "Free",
            LfoTrigger::Note => "Note",
        }
    }
}

pub const INSERT_TYPES: usize = 9;

/// Reads a variant by name; an unknown name (from a newer or hand-edited file) loads as the default.
fn by_name<'de, D: Deserializer<'de>, T: Copy + Debug + Default>(d: D, all: &[T]) -> Result<T, D::Error> {
    let name = String::deserialize(d)?;
    Ok(all.iter().copied().find(|v| format!("{v:?}") == name).unwrap_or_default())
}

macro_rules! deserialize_by_name {
    ($($t:ty),*) => {$(
        impl<'de> Deserialize<'de> for $t {
            fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
                by_name(d, &Self::ALL)
            }
        }
    )*};
}

deserialize_by_name!(LfoSync, LfoWave, LfoTrigger, InsertType);

/// The one effect on a track's own signal, as on SLOOP.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub enum InsertType {
    #[default]
    Off,
    Soft,
    Hard,
    Fold,
    Fuzz,
    Crush,
    Phaser,
    Flanger,
    Chorus,
}

impl InsertType {
    pub const ALL: [InsertType; INSERT_TYPES] = [
        InsertType::Off,
        InsertType::Soft,
        InsertType::Hard,
        InsertType::Fold,
        InsertType::Fuzz,
        InsertType::Crush,
        InsertType::Phaser,
        InsertType::Flanger,
        InsertType::Chorus,
    ];

    pub fn index(self) -> usize {
        self as usize
    }

    pub fn name(self) -> &'static str {
        match self {
            InsertType::Off => "Off",
            InsertType::Soft => "Soft",
            InsertType::Hard => "Hard",
            InsertType::Fold => "Fold",
            InsertType::Fuzz => "Fuzz",
            InsertType::Crush => "Crush",
            InsertType::Phaser => "Phaser",
            InsertType::Flanger => "Flanger",
            InsertType::Chorus => "Chorus",
        }
    }

    /// Where knobs A, B and C start, so the effect is clearly audible as soon as it's picked.
    pub fn default_knobs(self) -> [f32; 3] {
        match self {
            InsertType::Off | InsertType::Soft | InsertType::Hard | InsertType::Fold | InsertType::Fuzz => [0.5, 0.5, 0.5],
            InsertType::Crush => [0.6, 0.4, 1.0],
            InsertType::Phaser | InsertType::Flanger | InsertType::Chorus => [0.3, 0.5, 0.3],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn index_matches_position_in_all() {
        for (i, kind) in InsertType::ALL.into_iter().enumerate() {
            assert_eq!(kind.index(), i);
        }
    }

    #[test]
    fn sync_lengths_in_ticks() {
        let ticks: Vec<_> = LfoSync::ALL.iter().map(|s| s.ticks()).collect();
        let expected = [None, Some(1536), Some(768), Some(384), Some(192), Some(96), Some(48), Some(32), Some(24), Some(16), Some(12)];
        assert_eq!(ticks, expected);
    }
}
