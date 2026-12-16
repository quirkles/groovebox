//! Which laptop key does what.

use eframe::egui::{Key, Modifiers};

use crate::project::TrackId;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum KeyAction {
    /// Semitones above the octave's C: A is 0, W is 1, up to ; at 16.
    Note(u8),
    OctaveDown,
    OctaveUp,
    SelectTrack(TrackId),
    ToggleMute(TrackId),
    PlayStop,
    ToggleRecord,
    Undo,
    Redo,
    Save,
    Open,
}

/// The note keys in pitch order: a piano octave and a bit across the home row, sharps above.
const NOTE_KEYS: [Key; 17] = [
    Key::A,
    Key::W,
    Key::S,
    Key::E,
    Key::D,
    Key::F,
    Key::T,
    Key::G,
    Key::Y,
    Key::H,
    Key::U,
    Key::J,
    Key::K,
    Key::O,
    Key::L,
    Key::P,
    Key::Semicolon,
];

const TRACK_KEYS: [Key; 4] = [Key::Num1, Key::Num2, Key::Num3, Key::Num4];

/// Semitone offsets of the white keys, which play drums 0..=7 in order.
const WHITE_OFFSETS: [u8; 8] = [0, 2, 4, 5, 7, 9, 11, 12];

pub fn map_key(key: Key, mods: Modifiers) -> Option<KeyAction> {
    if mods.command {
        return match key {
            Key::Z if mods.shift => Some(KeyAction::Redo),
            Key::Z => Some(KeyAction::Undo),
            Key::S => Some(KeyAction::Save),
            Key::O => Some(KeyAction::Open),
            _ => None,
        };
    }
    if let Some(i) = TRACK_KEYS.iter().position(|k| *k == key) {
        let track = TrackId::ALL[i];
        return Some(if mods.shift { KeyAction::ToggleMute(track) } else { KeyAction::SelectTrack(track) });
    }
    match key {
        Key::Space => Some(KeyAction::PlayStop),
        Key::Enter => Some(KeyAction::ToggleRecord),
        Key::Z => Some(KeyAction::OctaveDown),
        Key::X => Some(KeyAction::OctaveUp),
        _ => NOTE_KEYS.iter().position(|k| *k == key).map(|i| KeyAction::Note(i as u8)),
    }
}

/// On the drum track the white keys play the eight drums; the black keys do nothing.
pub fn drum_for_offset(offset: u8) -> Option<u8> {
    WHITE_OFFSETS.iter().position(|o| *o == offset).map(|i| i as u8)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_note_key_maps_in_order() {
        for (i, key) in NOTE_KEYS.into_iter().enumerate() {
            assert_eq!(map_key(key, Modifiers::NONE), Some(KeyAction::Note(i as u8)));
        }
    }

    #[test]
    fn white_keys_are_drums() {
        let drums: Vec<_> = (0..=16).filter_map(drum_for_offset).collect();
        assert_eq!(drums, [0, 1, 2, 3, 4, 5, 6, 7]);
        assert_eq!(drum_for_offset(1), None);
        assert_eq!(drum_for_offset(12), Some(7));
    }

    #[test]
    fn unmapped_key_does_nothing() {
        assert_eq!(map_key(Key::Q, Modifiers::NONE), None);
        assert_eq!(map_key(Key::A, Modifiers::COMMAND), None);
    }
}
