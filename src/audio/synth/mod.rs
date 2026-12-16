pub mod presets;
pub mod track;
mod voice;

pub use presets::{Fm, Kind, SynthPreset, index_of, library, library_by_kind};
pub use track::{POLY_VOICES, SynthTrack};
