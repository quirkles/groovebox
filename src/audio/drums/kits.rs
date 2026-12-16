//! Drum sounds and kits. Every sound is synthesized; there are no samples.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DrumKind {
    Kick,
    Snare,
    Clap,
    ClosedHat,
    OpenHat,
    LowTom,
    HighTom,
    Cowbell,
}

/// This order is the drum index (0..8), the keys A S D F G H J K, and the grid rows top to bottom.
pub const DRUM_KINDS: [DrumKind; 8] = [
    DrumKind::Kick,
    DrumKind::Snare,
    DrumKind::Clap,
    DrumKind::ClosedHat,
    DrumKind::OpenHat,
    DrumKind::LowTom,
    DrumKind::HighTom,
    DrumKind::Cowbell,
];

impl DrumKind {
    pub fn name(self) -> &'static str {
        match self {
            DrumKind::Kick => "Kick",
            DrumKind::Snare => "Snare",
            DrumKind::Clap => "Clap",
            DrumKind::ClosedHat => "Closed hat",
            DrumKind::OpenHat => "Open hat",
            DrumKind::LowTom => "Low tom",
            DrumKind::HighTom => "High tom",
            DrumKind::Cowbell => "Cowbell",
        }
    }
}

/// What each field means depends on the drum:
/// - `tune_hz`: resting pitch (kick, snare body, toms, cowbell) or filter frequency (clap, hats).
/// - `decay`: seconds for the sound to fall by 60 dB.
/// - `tone`: pitch drop (kick, toms) or body-versus-noise mix (snare).
/// - `noise`: click (kick) or noise brightness (snare).
/// - `drive`: saturation, 0..=1.
#[derive(Clone, Copy, Debug)]
pub struct DrumSound {
    pub tune_hz: f32,
    pub decay: f32,
    pub tone: f32,
    pub noise: f32,
    pub drive: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct DrumKit {
    pub name: &'static str,
    pub sounds: [DrumSound; 8],
    /// Above 0, the whole kit is run through a sample-rate and bit reducer.
    pub crush: f32,
}

const fn s(tune_hz: f32, decay: f32, tone: f32, noise: f32, drive: f32) -> DrumSound {
    DrumSound { tune_hz, decay, tone, noise, drive }
}

const KITS: [DrumKit; 3] = [
    DrumKit {
        name: "808",
        sounds: [
            s(48.0, 0.6, 2.0, 0.1, 0.2),
            s(180.0, 0.25, 0.4, 0.6, 0.0),
            s(1_100.0, 0.25, 0.0, 0.0, 0.0),
            s(7_500.0, 0.05, 0.0, 0.0, 0.0),
            s(7_000.0, 0.45, 0.0, 0.0, 0.0),
            s(90.0, 0.4, 0.6, 0.0, 0.0),
            s(150.0, 0.3, 0.6, 0.0, 0.0),
            s(540.0, 0.35, 0.0, 0.0, 0.0),
        ],
        crush: 0.0,
    },
    DrumKit {
        name: "Tight",
        sounds: [
            s(55.0, 0.25, 1.5, 0.3, 0.4),
            s(220.0, 0.15, 0.3, 0.9, 0.2),
            s(1_400.0, 0.15, 0.0, 0.0, 0.0),
            s(9_000.0, 0.03, 0.0, 0.0, 0.0),
            s(8_500.0, 0.25, 0.0, 0.0, 0.0),
            s(110.0, 0.2, 0.4, 0.0, 0.0),
            s(180.0, 0.18, 0.4, 0.0, 0.0),
            s(600.0, 0.2, 0.0, 0.0, 0.0),
        ],
        crush: 0.0,
    },
    DrumKit {
        name: "Lo-fi",
        sounds: [
            s(45.0, 0.5, 2.5, 0.05, 0.6),
            s(160.0, 0.3, 0.5, 0.4, 0.4),
            s(900.0, 0.3, 0.0, 0.0, 0.0),
            s(6_000.0, 0.06, 0.0, 0.0, 0.0),
            s(5_500.0, 0.5, 0.0, 0.0, 0.0),
            s(80.0, 0.45, 0.8, 0.0, 0.0),
            s(130.0, 0.35, 0.8, 0.0, 0.0),
            s(500.0, 0.4, 0.0, 0.0, 0.0),
        ],
        crush: 0.6,
    },
];

pub fn kits() -> &'static [DrumKit] {
    &KITS
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::PRESET_COUNTS;

    #[test]
    fn kit_names() {
        assert_eq!(kits().iter().map(|k| k.name).collect::<Vec<_>>(), ["808", "Tight", "Lo-fi"]);
        assert_eq!(kits().len(), PRESET_COUNTS[3]);
    }
}
