mod analog;
pub mod presets;
pub mod track;
mod voice;

pub use presets::{Analog, Engine, Fm, Kind, PitchDrop, SynthPreset, index_of, library, library_by_kind};
pub use track::{POLY_VOICES, SynthTrack};
