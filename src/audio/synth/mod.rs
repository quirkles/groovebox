pub mod presets;
pub mod track;
mod voice;

pub use presets::{Fm, SynthPreset, presets_for};
pub use track::{POLY_VOICES, SynthTrack};
