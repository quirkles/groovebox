//! Keys, scales, snapping played notes into a scale, and building triads.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Scale {
    #[default]
    Chromatic,
    Major,
    Minor,
    Dorian,
    MajorPentatonic,
    MinorPentatonic,
    Blues,
}

impl Scale {
    pub const ALL: [Scale; 7] = [
        Scale::Chromatic,
        Scale::Major,
        Scale::Minor,
        Scale::Dorian,
        Scale::MajorPentatonic,
        Scale::MinorPentatonic,
        Scale::Blues,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Scale::Chromatic => "Off",
            Scale::Major => "Major",
            Scale::Minor => "Minor",
            Scale::Dorian => "Dorian",
            Scale::MajorPentatonic => "Major pentatonic",
            Scale::MinorPentatonic => "Minor pentatonic",
            Scale::Blues => "Blues",
        }
    }

    /// Semitones above the root that belong to the scale.
    pub fn intervals(self) -> &'static [u8] {
        match self {
            Scale::Chromatic => &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11],
            Scale::Major => &[0, 2, 4, 5, 7, 9, 11],
            Scale::Minor => &[0, 2, 3, 5, 7, 8, 10],
            Scale::Dorian => &[0, 2, 3, 5, 7, 9, 10],
            Scale::MajorPentatonic => &[0, 2, 4, 7, 9],
            Scale::MinorPentatonic => &[0, 3, 5, 7, 10],
            Scale::Blues => &[0, 3, 5, 6, 7, 10],
        }
    }

    /// The seven-note scale chords are built from.
    fn chord_scale(self) -> Option<Scale> {
        match self {
            Scale::Chromatic => None,
            Scale::Major | Scale::MajorPentatonic => Some(Scale::Major),
            Scale::Minor | Scale::MinorPentatonic | Scale::Blues => Some(Scale::Minor),
            Scale::Dorian => Some(Scale::Dorian),
        }
    }
}

fn pitch_class(pitch: i32, root: u8) -> u8 {
    (pitch - root as i32).rem_euclid(12) as u8
}

pub fn in_scale(pitch: u8, root: u8, scale: Scale) -> bool {
    scale.intervals().contains(&pitch_class(pitch as i32, root))
}

/// The nearest in-scale note; ties go down.
pub fn snap_to_scale(pitch: u8, root: u8, scale: Scale) -> u8 {
    let p = pitch as i32;
    for d in 0..=6 {
        for candidate in [p - d, p + d] {
            if (0..=127).contains(&candidate) && in_scale(candidate as u8, root, scale) {
                return candidate as u8;
            }
        }
    }
    pitch
}

/// A three-note chord built on `pitch` from the scale's own notes.
pub fn triad(pitch: u8, root: u8, scale: Scale) -> [u8; 3] {
    let clamp = |n: i32| n.clamp(0, 127) as u8;
    let Some(chord_scale) = scale.chord_scale() else {
        let p = pitch as i32;
        return [clamp(p), clamp(p + 4), clamp(p + 7)];
    };
    // Snap within the chosen scale, then onto the chord scale (Blues has a note the minor scale lacks).
    let snapped = snap_to_scale(snap_to_scale(pitch, root, scale), root, chord_scale) as i32;
    let steps = chord_scale.intervals();
    let class = pitch_class(snapped, root);
    let degree = steps.iter().position(|&s| s == class).unwrap_or(0);
    let octave_root = snapped - class as i32;
    let note = |offset: usize| {
        let idx = degree + offset;
        clamp(octave_root + 12 * (idx / steps.len()) as i32 + steps[idx % steps.len()] as i32)
    };
    [note(0), note(2), note(4)]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snap_keeps_in_scale_notes() {
        assert_eq!(snap_to_scale(64, 0, Scale::Major), 64);
    }

    #[test]
    fn snap_ties_go_down() {
        assert_eq!(snap_to_scale(61, 0, Scale::Major), 60);
    }

    #[test]
    fn snap_respects_root() {
        assert_eq!(snap_to_scale(70, 9, Scale::Minor), 69);
    }

    #[test]
    fn chromatic_never_snaps() {
        assert_eq!(snap_to_scale(61, 0, Scale::Chromatic), 61);
    }

    #[test]
    fn triads_are_diatonic() {
        assert_eq!(triad(60, 0, Scale::Major), [60, 64, 67]);
        assert_eq!(triad(62, 0, Scale::Major), [62, 65, 69]);
        assert_eq!(triad(69, 9, Scale::Minor), [69, 72, 76]);
    }

    #[test]
    fn triad_without_scale_is_major() {
        assert_eq!(triad(61, 0, Scale::Chromatic), [61, 65, 68]);
    }

    #[test]
    fn pentatonic_triads_use_parent_scale() {
        assert_eq!(triad(62, 0, Scale::MajorPentatonic), [62, 65, 69]);
    }

    #[test]
    fn triad_snaps_its_root_first() {
        assert_eq!(triad(61, 0, Scale::Major), [60, 64, 67]);
    }

    #[test]
    fn in_scale_checks_membership() {
        assert!(in_scale(64, 0, Scale::Major));
        assert!(!in_scale(61, 0, Scale::Major));
        assert!(in_scale(61, 0, Scale::Chromatic));
    }
}
