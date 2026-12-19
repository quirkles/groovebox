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

const KITS: [DrumKit; 10] = [
    DrumKit {
        name: "808",
        sounds: [
            s(48.0, 0.6, 2.0, 0.1, 0.2),
            s(180.0, 0.25, 0.4, 0.6, 0.0),
            s(1_100.0, 0.25, 0.0, 0.0, 0.0),
            s(7_000.0, 0.12, 0.0, 0.0, 0.0),
            s(7_000.0, 0.45, 0.0, 0.0, 0.0),
            s(90.0, 0.4, 0.9, 0.0, 0.3),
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
            s(8_000.0, 0.08, 0.0, 0.0, 0.0),
            s(8_500.0, 0.25, 0.0, 0.0, 0.0),
            s(110.0, 0.2, 0.7, 0.0, 0.3),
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
            s(6_000.0, 0.14, 0.0, 0.0, 0.0),
            s(5_500.0, 0.5, 0.0, 0.0, 0.0),
            s(80.0, 0.45, 1.1, 0.0, 0.3),
            s(130.0, 0.35, 0.8, 0.0, 0.0),
            s(500.0, 0.4, 0.0, 0.0, 0.0),
        ],
        crush: 0.6,
    },
    DrumKit {
        name: "909",
        // A punchy kick with a click on top, bright hats.
        sounds: [
            s(52.0, 0.35, 2.5, 0.5, 0.3),
            s(200.0, 0.2, 0.45, 0.8, 0.1),
            s(1_200.0, 0.2, 0.0, 0.0, 0.0),
            s(8_500.0, 0.1, 0.0, 0.0, 0.0),
            s(9_500.0, 0.35, 0.0, 0.0, 0.0),
            s(100.0, 0.3, 1.0, 0.0, 0.3),
            s(160.0, 0.25, 0.7, 0.0, 0.0),
            s(560.0, 0.3, 0.0, 0.0, 0.0),
        ],
        crush: 0.0,
    },
    DrumKit {
        name: "House",
        // A round kick and a crisp clap.
        sounds: [
            s(50.0, 0.45, 1.8, 0.2, 0.15),
            s(190.0, 0.2, 0.4, 0.7, 0.0),
            s(1_300.0, 0.22, 0.0, 0.0, 0.0),
            s(7_500.0, 0.11, 0.0, 0.0, 0.0),
            s(8_000.0, 0.4, 0.0, 0.0, 0.0),
            s(95.0, 0.35, 0.8, 0.0, 0.3),
            s(150.0, 0.3, 0.5, 0.0, 0.0),
            s(560.0, 0.3, 0.0, 0.0, 0.0),
        ],
        crush: 0.0,
    },
    DrumKit {
        name: "Trap",
        // A long booming kick; a tight snare and clap.
        sounds: [
            s(42.0, 1.2, 2.5, 0.15, 0.35),
            s(230.0, 0.12, 0.3, 0.9, 0.1),
            s(1_500.0, 0.12, 0.0, 0.0, 0.0),
            s(8_500.0, 0.08, 0.0, 0.0, 0.0),
            s(9_000.0, 0.3, 0.0, 0.0, 0.0),
            s(85.0, 0.5, 1.2, 0.0, 0.3),
            s(140.0, 0.4, 0.9, 0.0, 0.0),
            s(800.0, 0.2, 0.0, 0.0, 0.0),
        ],
        crush: 0.0,
    },
    DrumKit {
        name: "Techno",
        // Hard, short and driven.
        sounds: [
            s(55.0, 0.3, 2.0, 0.4, 0.7),
            s(210.0, 0.15, 0.35, 0.8, 0.5),
            s(1_200.0, 0.15, 0.0, 0.0, 0.3),
            s(8_000.0, 0.09, 0.0, 0.0, 0.3),
            s(8_500.0, 0.2, 0.0, 0.0, 0.3),
            s(105.0, 0.25, 0.8, 0.0, 0.7),
            s(170.0, 0.2, 0.5, 0.0, 0.4),
            s(620.0, 0.2, 0.0, 0.0, 0.3),
        ],
        crush: 0.0,
    },
    DrumKit {
        name: "606",
        // After the TR-606: the 808's little sibling, thin and ticking, with bright hats.
        sounds: [
            s(55.0, 0.35, 1.2, 0.3, 0.3),
            s(190.0, 0.15, 0.35, 0.6, 0.0),
            s(1_100.0, 0.2, 0.0, 0.0, 0.0),
            s(9_000.0, 0.09, 0.0, 0.0, 0.0),
            s(9_500.0, 0.3, 0.0, 0.0, 0.0),
            s(100.0, 0.25, 1.0, 0.0, 0.3),
            s(160.0, 0.2, 0.6, 0.0, 0.0),
            s(800.0, 0.15, 0.0, 0.0, 0.0),
        ],
        crush: 0.0,
    },
    DrumKit {
        name: "CR-78",
        // After the CompuRhythm CR-78: soft, round and a little vintage-polite.
        sounds: [
            s(60.0, 0.25, 0.4, 0.1, 0.0),
            s(220.0, 0.12, 0.6, 0.3, 0.0),
            s(1_000.0, 0.15, 0.0, 0.0, 0.0),
            s(10_000.0, 0.1, 0.0, 0.0, 0.0),
            s(10_000.0, 0.35, 0.0, 0.0, 0.0),
            s(110.0, 0.3, 0.9, 0.0, 0.3),
            s(170.0, 0.25, 0.5, 0.0, 0.0),
            s(700.0, 0.12, 0.0, 0.0, 0.0),
        ],
        crush: 0.0,
    },
    DrumKit {
        name: "Boom Bap",
        // '90s hip-hop off a sampler like the SP-1200: thick, dusty and gritty.
        sounds: [
            s(52.0, 0.35, 0.8, 0.25, 0.5),
            s(200.0, 0.2, 0.25, 0.8, 0.3),
            s(1_000.0, 0.2, 0.0, 0.0, 0.2),
            s(7_000.0, 0.1, 0.0, 0.0, 0.0),
            s(7_500.0, 0.3, 0.0, 0.0, 0.0),
            s(95.0, 0.3, 0.9, 0.0, 0.4),
            s(150.0, 0.25, 0.6, 0.0, 0.2),
            s(650.0, 0.15, 0.0, 0.0, 0.0),
        ],
        crush: 0.45,
    },
];

pub fn kits() -> &'static [DrumKit] {
    &KITS
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::KIT_COUNT;

    #[test]
    fn kits_end_with_the_classic_machines() {
        assert_eq!(
            kits().iter().map(|k| k.name).collect::<Vec<_>>(),
            ["808", "Tight", "Lo-fi", "909", "House", "Trap", "Techno", "606", "CR-78", "Boom Bap"]
        );
        assert_eq!(kits().len(), KIT_COUNT);
    }

    /// One bar at 120 BPM: kick on every beat, clap on 2 and 4, closed hat on the off-beats.
    fn bar(kit: usize) -> Vec<f32> {
        const SR: f32 = 48_000.0;
        let beat = (0.5 * SR) as usize;
        let mut drums = crate::audio::drums::DrumTrack::new(SR);
        drums.set_kit(kit);
        (0..4 * beat)
            .map(|i| {
                if i % beat == 0 {
                    drums.trigger(0, 0.8);
                    if (i / beat) % 2 == 1 {
                        drums.trigger(2, 0.8);
                    }
                }
                if i % beat == beat / 2 {
                    drums.trigger(3, 0.8);
                }
                drums.render()
            })
            .collect()
    }

    #[test]
    fn every_kit_is_finite_bounded_and_about_as_loud() {
        use crate::audio::test_util::{peak, rms};
        let reference = rms(&bar(0));
        for (idx, kit) in kits().iter().enumerate() {
            let s = bar(idx);
            assert!(s.iter().all(|x| x.is_finite()) && peak(&s) <= 1.5, "{}: peak {}", kit.name, peak(&s));
            let db = 20.0 * (rms(&s) / reference).log10();
            assert!(db.abs() <= 4.0, "{} is {db:.1} dB from the 808 kit", kit.name);
        }
    }
}
