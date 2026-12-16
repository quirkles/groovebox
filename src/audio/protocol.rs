//! Messages between the UI thread and the audio thread.

use std::time::Instant;

use crate::project::{GlobalFx, Pattern, TrackId, TrackParams};
use crate::record::RawPlay;

#[derive(Debug, PartialEq)]
pub enum AudioCommand {
    /// A key went down. `key_time` is when the UI saw it, for the latency readout.
    NoteOn { track: TrackId, pitch: u8, velocity: f32, key_time: Option<Instant> },
    NoteOff { track: TrackId, pitch: u8 },
    /// Release every note on every track (focus lost, file dialog opening).
    AllLiveNotesOff,
    Play { count_in: bool },
    Stop,
    SetRecording(bool),
    SetMetronome(bool),
    SetPattern { track: TrackId, pattern: Box<Pattern> },
    SetLoopTicks(u32),
    SetTempo(f32),
    SetSwing(f32),
    SetTrackParams { track: TrackId, params: TrackParams },
    SetPreset { track: TrackId, preset: usize },
    SetGlobalFx(GlobalFx),
}

#[derive(Debug)]
pub enum AudioEvent {
    /// A note played while recording, stamped with the transport position.
    Played(RawPlay),
    /// How long a key press took to reach the audio thread.
    LatencySample { queue_ms: f32 },
    /// A replaced pattern, sent back so the UI thread frees it instead of the audio thread.
    Garbage(Box<Pattern>),
}

pub const COMMAND_CAPACITY: usize = 1024;
pub const EVENT_CAPACITY: usize = 1024;
