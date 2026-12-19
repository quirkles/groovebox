//! The project: everything that gets saved, and that the UI edits.

use serde::{Deserialize, Serialize};

use super::sound::{INSERT_TYPES, InsertType, LfoSync, LfoTrigger, LfoWave};

use super::history::NoteState;
use crate::music::scale::Scale;
use crate::music::timing::{TICKS_PER_BAR, TICKS_PER_STEP};

pub const NORMAL_VELOCITY: f32 = 0.8;
pub const ACCENT_VELOCITY: f32 = 1.0;
/// Presets on the Chords, Lead and Bass tracks, and kits on Drums.
/// The sound each synth track (Chords, Lead, Bass) starts on.
pub const DEFAULT_SOUNDS: [&str; 3] = ["Warm Pad", "Saw Lead", "Sub Bass"];

/// How many drum kits there are.
pub const KIT_COUNT: usize = 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TrackId {
    Chords,
    Lead,
    Bass,
    Drums,
}

impl TrackId {
    pub const ALL: [TrackId; 4] = [TrackId::Chords, TrackId::Lead, TrackId::Bass, TrackId::Drums];

    pub fn index(self) -> usize {
        self as usize
    }

    pub fn name(self) -> &'static str {
        match self {
            TrackId::Chords => "Chords",
            TrackId::Lead => "Lead",
            TrackId::Bass => "Bass",
            TrackId::Drums => "Drums",
        }
    }

    pub fn is_synth(self) -> bool {
        self != TrackId::Drums
    }
}

/// One note. On the drum track, `pitch` is the drum index (0..8).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Note {
    pub start: u32,
    pub len: u32,
    pub pitch: u8,
    pub velocity: f32,
}

/// A track's notes, kept sorted by (start, pitch) with no two sharing both.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Pattern {
    notes: Vec<Note>,
}

impl Pattern {
    pub fn notes(&self) -> &[Note] {
        &self.notes
    }

    pub fn insert(&mut self, note: Note) {
        match self.search(note.start, note.pitch) {
            Ok(i) => self.notes[i] = note,
            Err(i) => self.notes.insert(i, note),
        }
    }

    fn search(&self, start: u32, pitch: u8) -> Result<usize, usize> {
        self.notes.binary_search_by(|n| (n.start, n.pitch).cmp(&(start, pitch)))
    }

    pub fn find(&self, start: u32, pitch: u8) -> Option<usize> {
        self.search(start, pitch).ok()
    }

    pub fn remove_at(&mut self, idx: usize) -> Note {
        self.notes.remove(idx)
    }

    pub fn move_note(&mut self, idx: usize, start: u32, pitch: u8, loop_ticks: u32) -> usize {
        let mut note = self.notes.remove(idx);
        note.start = start.min(loop_ticks.saturating_sub(note.len));
        note.pitch = pitch;
        self.insert(note);
        self.find(note.start, note.pitch).expect("just inserted")
    }

    pub fn set_len(&mut self, idx: usize, len: u32, loop_ticks: u32) {
        let note = &mut self.notes[idx];
        let max = loop_ticks.saturating_sub(note.start).max(1);
        note.len = len.clamp(1, max);
    }

    pub fn clear(&mut self) {
        self.notes.clear();
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum LoopBars {
    One,
    #[default]
    Two,
    Four,
}

impl LoopBars {
    pub const ALL: [LoopBars; 3] = [LoopBars::One, LoopBars::Two, LoopBars::Four];

    pub fn bars(self) -> u32 {
        match self {
            LoopBars::One => 1,
            LoopBars::Two => 2,
            LoopBars::Four => 4,
        }
    }

    pub fn ticks(self) -> u32 {
        self.bars() * TICKS_PER_BAR
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum DelayTime {
    Eighth,
    #[default]
    DottedEighth,
    Quarter,
}

impl DelayTime {
    pub const ALL: [DelayTime; 3] = [DelayTime::Eighth, DelayTime::DottedEighth, DelayTime::Quarter];

    pub fn beats(self) -> f32 {
        match self {
            DelayTime::Eighth => 0.5,
            DelayTime::DottedEighth => 0.75,
            DelayTime::Quarter => 1.0,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            DelayTime::Eighth => "1/8",
            DelayTime::DottedEighth => "1/8 dotted",
            DelayTime::Quarter => "1/4",
        }
    }
}

/// Knob values for one track. All 0..=1 except `filter`, `env_filter` and `env_pitch` (−1..=1).
/// `attack`, `release`, `tune`, `decay`, `cutoff`, `resonance` and `sustain` at 0.5 leave the
/// preset as designed; every amount and send at 0 and the insert Off leave the sound untouched.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TrackParams {
    pub volume: f32,
    pub filter: f32,
    pub reverb: f32,
    pub delay: f32,
    pub attack: f32,
    pub release: f32,
    pub tune: f32,
    /// Drum decay, and the synth envelope's decay.
    pub decay: f32,
    pub muted: bool,
    /// While any track is soloed, only soloed tracks are heard.
    pub solo: bool,
    /// The synth's own low-pass filter, relative to the preset.
    pub cutoff: f32,
    pub resonance: f32,
    pub sustain: f32,
    /// How far the envelope moves the cutoff (±4 octaves) and the pitch (±12 semitones).
    pub env_filter: f32,
    pub env_pitch: f32,
    /// The LFO's own speed, used when `lfo_sync` is Off.
    pub lfo_rate: f32,
    pub lfo_sync: LfoSync,
    pub lfo_wave: LfoWave,
    pub lfo_trigger: LfoTrigger,
    /// How far the LFO moves pitch (±2 semitones), cutoff (±3 octaves) and volume.
    pub lfo_pitch: f32,
    pub lfo_filter: f32,
    pub lfo_volume: f32,
    pub insert: InsertType,
    /// Knobs A, B and C for every insert type, so each type keeps its own settings.
    pub insert_knobs: [[f32; 3]; INSERT_TYPES],
    pub insert_mix: f32,
    /// Send to the global chorus.
    pub chorus: f32,
    /// Where the track sits: −1 left, 0 centre, 1 right.
    pub pan: f32,
    /// The sound's own three knobs (Shape, then Detune and Width or Ratio and Feedback); 0.5 is
    /// the sound as it was made.
    pub engine: [f32; 3],
    /// How far each note pushes Shape (−1..=1), following the envelope.
    pub env_shape: f32,
    /// How far the LFO moves Shape.
    pub lfo_shape: f32,
}

impl TrackParams {
    /// Knobs A, B and C of the insert type in use.
    pub fn active_insert_knobs(&self) -> [f32; 3] {
        self.insert_knobs[self.insert.index()]
    }
}

impl Default for TrackParams {
    fn default() -> Self {
        TrackParams {
            volume: 0.7,
            filter: 0.0,
            reverb: 0.0,
            delay: 0.0,
            attack: 0.5,
            release: 0.5,
            tune: 0.5,
            decay: 0.5,
            muted: false,
            solo: false,
            cutoff: 0.5,
            resonance: 0.5,
            sustain: 0.5,
            env_filter: 0.0,
            env_pitch: 0.0,
            lfo_rate: 0.5,
            lfo_sync: LfoSync::Off,
            lfo_wave: LfoWave::Sine,
            lfo_trigger: LfoTrigger::Free,
            lfo_pitch: 0.0,
            lfo_filter: 0.0,
            lfo_volume: 0.0,
            insert: InsertType::Off,
            insert_knobs: InsertType::ALL.map(InsertType::default_knobs),
            insert_mix: 1.0,
            chorus: 0.0,
            pan: 0.0,
            engine: [0.5; 3],
            env_shape: 0.0,
            lfo_shape: 0.0,
        }
    }
}

/// Which tracks make no sound: muted ones, and, while any track is soloed, every track that isn't.
/// Mute wins over solo.
pub fn silenced(params: &[TrackParams; 4]) -> [bool; 4] {
    let any_solo = params.iter().any(|p| p.solo);
    params.map(|p| p.muted || (any_solo && !p.solo))
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GlobalFx {
    pub delay_time: DelayTime,
    /// 0..=0.9
    pub feedback: f32,
    pub master: f32,
}

impl Default for GlobalFx {
    fn default() -> Self {
        GlobalFx { delay_time: DelayTime::DottedEighth, feedback: 0.4, master: 0.8 }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TrackState {
    /// Drums: the kit's index. Synth tracks: only read from files saved before sounds had names.
    pub preset: usize,
    /// Synth tracks: the sound's name in the sound library. Empty on Drums.
    pub sound: String,
    pub params: TrackParams,
    pub pattern: Pattern,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Project {
    pub version: u32,
    pub tempo_bpm: f32,
    pub swing: f32,
    pub root: u8,
    pub scale: Scale,
    pub chord_mode: bool,
    pub quantize: bool,
    pub metronome: bool,
    pub loop_bars: LoopBars,
    pub fx: GlobalFx,
    pub tracks: [TrackState; 4],
}

impl Default for Project {
    fn default() -> Self {
        let loop_bars = LoopBars::Two;
        let mut tracks: [TrackState; 4] = Default::default();
        for (track, sound) in tracks.iter_mut().zip(DEFAULT_SOUNDS) {
            track.sound = sound.to_owned();
        }
        tracks[TrackId::Chords.index()].params.reverb = 0.25;
        let lead = &mut tracks[TrackId::Lead.index()].params;
        lead.reverb = 0.15;
        lead.delay = 0.2;
        let drums = &mut tracks[TrackId::Drums.index()];
        drums.params.volume = 0.8;
        drums.params.reverb = 0.1;
        drums.pattern = starter_beat(loop_bars.bars());
        Project {
            version: 1,
            tempo_bpm: 110.0,
            swing: 0.0,
            root: 0,
            scale: Scale::Chromatic,
            chord_mode: true,
            quantize: true,
            metronome: false,
            loop_bars,
            fx: GlobalFx::default(),
            tracks,
        }
    }
}

/// Kick on the beats, clap on 2 and 4, closed hat on the off-beats.
fn starter_beat(bars: u32) -> Pattern {
    const KICK: u8 = 0;
    const CLAP: u8 = 2;
    const CLOSED_HAT: u8 = 3;
    let hits: [(u8, &[u32]); 3] = [(KICK, &[0, 4, 8, 12]), (CLAP, &[4, 12]), (CLOSED_HAT, &[2, 6, 10, 14])];
    let mut pattern = Pattern::default();
    for bar in 0..bars {
        for (drum, steps) in hits {
            for step in steps {
                let start = bar * TICKS_PER_BAR + step * TICKS_PER_STEP;
                pattern.insert(Note { start, len: TICKS_PER_STEP, pitch: drum, velocity: NORMAL_VELOCITY });
            }
        }
    }
    pattern
}

impl Project {
    pub fn track(&self, id: TrackId) -> &TrackState {
        &self.tracks[id.index()]
    }

    pub fn track_mut(&mut self, id: TrackId) -> &mut TrackState {
        &mut self.tracks[id.index()]
    }

    pub fn loop_ticks(&self) -> u32 {
        self.loop_bars.ticks()
    }

    pub fn note_state(&self) -> NoteState {
        NoteState { loop_bars: self.loop_bars, patterns: self.tracks.each_ref().map(|t| t.pattern.clone()) }
    }

    pub fn restore(&mut self, s: NoteState) {
        self.loop_bars = s.loop_bars;
        for (track, pattern) in self.tracks.iter_mut().zip(s.patterns) {
            track.pattern = pattern;
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn n(start: u32, pitch: u8) -> Note {
        Note { start, len: 24, pitch, velocity: 0.8 }
    }

    #[test]
    fn default_project_has_starter_beat() {
        let p = Project::default();
        let count = |d| p.track(TrackId::Drums).pattern.notes().iter().filter(|x| x.pitch == d).count();
        assert_eq!(p.loop_bars, LoopBars::Two);
        assert_eq!((count(0), count(2), count(3)), (8, 4, 8));
        for t in [TrackId::Chords, TrackId::Lead, TrackId::Bass] {
            assert!(p.track(t).pattern.notes().is_empty());
        }
    }

    #[test]
    fn insert_sorts_and_replaces() {
        let mut p = Pattern::default();
        p.insert(n(48, 60));
        p.insert(n(0, 64));
        p.insert(n(0, 60));
        p.insert(Note { velocity: 1.0, ..n(48, 60) });
        let keys: Vec<_> = p.notes().iter().map(|x| (x.start, x.pitch)).collect();
        assert_eq!(keys, [(0, 60), (0, 64), (48, 60)]);
        assert_eq!(p.notes()[2].velocity, 1.0);
    }

    #[test]
    fn find_locates_notes() {
        let mut p = Pattern::default();
        p.insert(n(0, 60));
        p.insert(n(24, 62));
        assert_eq!(p.find(24, 62), Some(1));
        assert_eq!(p.find(24, 60), None);
    }

    #[test]
    fn move_and_resize_stay_inside_loop() {
        let mut p = Pattern::default();
        p.insert(Note { len: 48, ..n(0, 60) });
        let i = p.move_note(0, 380, 62, 384);
        assert_eq!((p.notes()[i].start, p.notes()[i].pitch), (336, 62));
        p.set_len(i, 999, 384);
        assert_eq!(p.notes()[i].len, 48);
        p.set_len(i, 0, 384);
        assert_eq!(p.notes()[i].len, 1);
    }

    #[test]
    fn loop_bar_ticks() {
        assert_eq!(LoopBars::ALL.map(|b| b.ticks()), [384, 768, 1536]);
    }

    #[test]
    fn note_state_round_trips() {
        let mut p = Project::default();
        let s = p.note_state();
        p.track_mut(TrackId::Drums).pattern.clear();
        p.loop_bars = LoopBars::Four;
        p.restore(s);
        assert_eq!(p, Project::default());
    }

    #[test]
    fn silenced_follows_mute_and_solo() {
        let mut p = [TrackParams::default(); 4];
        assert_eq!(silenced(&p), [false; 4]);
        p[1].solo = true;
        assert_eq!(silenced(&p), [true, false, true, true]);
        p[3].solo = true;
        assert_eq!(silenced(&p), [true, false, true, false]);
        p[1].muted = true; // mute wins over solo
        assert_eq!(silenced(&p), [true, true, true, false]);
    }
}
