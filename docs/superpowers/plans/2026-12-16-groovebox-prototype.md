# Groovebox Prototype Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A macOS Rust desktop groovebox with four tracks (chords, lead, bass, drums). Alex plays laptop keys into a looping pattern, edits drums and notes on grids, and shapes the sound with a few knobs. It should be enough to judge whether an FM-1 running SLOOP would get used.

**Architecture:** One crate (lib + bin).
- **Pure modules** (`music`, `project`, `record`, `input`, `session`) hold every decision and are unit-tested without audio or a window.
- **The audio thread** runs `audio::Engine` from a cpal callback. It owns the sequencer, synths, drums and effects, and never allocates, frees or locks.
- **The egui app** (`ui`) draws the screen and forwards keys.

The UI sends `AudioCommand`s to the audio thread through an rtrb ring buffer. The audio thread sends `AudioEvent`s back through a second ring buffer, plus an atomic playhead. The UI owns the project, which is the source of truth and holds the undo history. When a pattern changes, the UI sends a whole-pattern snapshot to the audio thread.

**Tech Stack:** Rust ≥ 1.95 (edition 2024), eframe/egui 0.38, cpal 0.18, fundsp 0.23 (reverb and limiter only), rtrb 0.4, serde + serde_json, rfd 0.18, anyhow. Dev only: hound 3.5, tempfile 3.

**Spec:** `docs/superpowers/specs/2026-12-16-groovebox-design.md`. Read it before starting any task.

## Global Constraints

- Rust desktop app on macOS. "It only needs to run on Alex's Mac."
- "Key-to-sound latency: under 20 ms from key press to sound, with about 10 ms as the aim. Measure it early, before building much on top."
- "Timing has to stay tight however busy the UI is." So the audio callback never allocates, frees, locks, does I/O or blocks:
  - `Engine::new` allocates everything up front.
  - Sorting uses `sort_unstable_by`, which works in place.
  - Code pushes only into vecs that have spare reserved capacity.
- "No stuck notes. A note whose key was released, or whose key was held when the window lost focus, must stop."
- "No text fields may steal keyboard focus during normal playing." So no `TextEdit` or editable `DragValue` anywhere. Keys are taken out of egui's input in `App::raw_input_hook` before any widget sees them.
- "Changing the key or scale never changes notes already recorded."
- Live recording into the loop stays the centre. The spec's non-goals are binding: no timeline, song mode, samples, MIDI, arpeggiator, automation or audio export.
- Timing grid: 96 ticks per quarter note, 24 ticks per 1/16 step, 16 steps per 4/4 bar (384 ticks). Loop length is 1, 2 or 4 bars.
- Key layout: `A W S E D F T G Y H U J K O L P ;` play semitones 0 to 16 above the octave's C. Z and X shift the octave down and up.
- Use only the dependencies in Tech Stack. Any other runtime crate needs its reason stated in the commit message.
- Every commit message ends with the line `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`.
- Alex's machine rule: never more than 4 processes at once in total (subagents, background commands, watchers). Close any `cargo run` window once a check is done.

## Review Focus

1. **A key held while something changes.** If the selected track, octave or scale changes, the window loses focus, or a file dialog opens while a key is held, exactly the pitches that key started must stop, on the track they started on. Tests: Task 10 (`release_goes_to_the_track_that_was_pressed`, `release_ignores_octave_and_scale_changes`, `release_all_stops_everything_held`) and Task 17 (`dialog_releases_held_keys`).
2. **Dense playing.** With 9 or more chord notes, all four tracks busy, and sends and feedback at maximum, voices get stolen and output stays finite and within ±1.0. Tests: Task 6 (`ninth_note_steals_oldest`, `every_preset_is_finite_and_bounded_under_a_full_chord`) and Task 9 (`output_never_exceeds_full_scale`).
3. **Tempo or loop length changed while playing.** Every note still fires exactly once per cycle, and none fire past the loop end. Tests: Task 8 (`tempo_change_mid_play_fires_each_note_once`, `notes_beyond_loop_end_never_fire`).
4. **Recording edge cases.** A key hit just before beat 1 lands on beat 1. A key hit during the count-in is ignored. A note held across the loop end is clamped. A note still held when you stop is closed. Tests: Task 4.
5. **Bad project files.** Opening a corrupt, old or out-of-range file shows an error and leaves the current project untouched. Out-of-range values are sanitized, and missing fields fall back to defaults. Tests: Task 3 and Task 17 (`failed_open_keeps_current_project`).

---

## File Structure

```
groovebox/
  Cargo.toml
  examples/render_presets.rs     writes a WAV of every preset and kit to target/renders/
  src/
    main.rs                      start audio, open window
    lib.rs                       module tree
    music/    timing.rs          ticks, swing, quantize
              scale.rs           scales, snapping, triads
    project/  model.rs           Project, tracks, patterns, notes, defaults
              edit.rs            drum-step cycling, loop resizing
              history.rs         undo/redo snapshots
              file.rs            save/load/sanitize
    record/   recorder.rs        played notes → pattern notes
    input/    keymap.rs          laptop key → action
              live.rs            held-key tracking, pitch resolution
    session.rs                   UI-side controller: actions → project changes + audio commands
    audio/    protocol.rs        AudioCommand, AudioEvent
              params.rs          knob → value mappings
              dsp/osc.rs env.rs filter.rs delay.rs
              synth/presets.rs voice.rs track.rs
              drums/kits.rs voice.rs track.rs
              metronome.rs
              sequencer.rs       transport + scheduling
              engine.rs          audio-thread state and render loop
              sync.rs            project diff → audio commands
              device.rs          cpal stream, AudioHandle
    ui/       app.rs             eframe App: input hook, layout
              knob.rs transport.rs tracks.rs grid_geom.rs drum_grid.rs note_grid.rs
```

Each directory has a `mod.rs`. Unit tests live in `#[cfg(test)] mod tests` at the bottom of each file. Shared test helpers sit inside those modules; each task names the helpers it needs.

---

### Task 1: Scaffold, timing and scale math

**Files:**
- Create: `Cargo.toml`, `src/lib.rs`, `src/main.rs` (placeholder `fn main() {}`), `src/music/{mod.rs,timing.rs,scale.rs}`

**Interfaces:**
- Produces:
```rust
// music::timing
pub const TICKS_PER_QUARTER: u32 = 96;
pub const TICKS_PER_STEP: u32 = 24;
pub const STEPS_PER_BAR: u32 = 16;
pub const TICKS_PER_BAR: u32 = 384;
pub fn samples_per_tick(sample_rate: f32, bpm: f32) -> f64;
pub fn swing_tick(tick: f64, swing: f32) -> f64;    // straight → swung
pub fn unswing_tick(tick: f64, swing: f32) -> f64;  // swung → straight
pub fn quantize_tick(tick: f64) -> u32;             // nearest step, ties round up
// music::scale
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Scale { #[default] Chromatic, Major, Minor, Dorian, MajorPentatonic, MinorPentatonic, Blues }
impl Scale { pub const ALL: [Scale; 7]; pub fn name(self) -> &'static str; pub fn intervals(self) -> &'static [u8]; }
pub fn in_scale(pitch: u8, root: u8, scale: Scale) -> bool;
pub fn snap_to_scale(pitch: u8, root: u8, scale: Scale) -> u8;  // nearest in-scale note, ties go down
pub fn triad(pitch: u8, root: u8, scale: Scale) -> [u8; 3];
```

- [ ] **Step 1: Update Rust and set up the repo**

```bash
rustup update stable && rustc --version     # must print 1.95 or newer (eframe 0.38 needs it)
cd ~/code/groovebox
git init -b main && git add docs && git commit -m "docs: groovebox design and plan" -m "Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
git switch -c prototype
cargo init --lib --name groovebox            # then add src/main.rs
```

`Cargo.toml`: package `groovebox`, `edition = "2024"`, `rust-version = "1.95"`. Dependencies: `eframe = "0.38"`, `cpal = "0.18"`, `fundsp = "0.23"`, `rtrb = "0.4"`, `serde = { version = "1", features = ["derive"] }`, `serde_json = "1"`, `rfd = "0.18"`, `anyhow = "1"`. Dev-dependencies: `hound = "3.5"`, `tempfile = "3"`. Add `[profile.dev] opt-level = 1` and `[profile.dev.package."*"] opt-level = 3`, so DSP tests and debug runs aren't painfully slow.

- [ ] **Step 2: Write the failing tests**

```rust
// timing.rs
#[test] fn bar_constants() { assert_eq!((TICKS_PER_BAR, TICKS_PER_STEP), (384, 24)); }
#[test] fn zero_swing_is_identity() { for t in [0.0, 12.0, 24.0, 47.0, 96.0] { assert_eq!(swing_tick(t, 0.0), t); } }
#[test] fn full_swing_moves_offbeat_sixteenth_to_75_percent() {
    assert_eq!(swing_tick(24.0, 1.0), 36.0); assert_eq!(swing_tick(48.0, 1.0), 48.0);
    assert_eq!(swing_tick(72.0, 1.0), 84.0); assert_eq!(swing_tick(12.0, 1.0), 18.0);
}
#[test] fn unswing_inverts_swing() {
    for s in [0.0, 0.3, 1.0] { for t in [0.0, 5.0, 24.0, 30.0, 47.9, 383.0] {
        assert!((unswing_tick(swing_tick(t, s), s) - t).abs() < 1e-6);
    } }
}
#[test] fn quantize_rounds_to_nearest_step() { assert_eq!((quantize_tick(11.9), quantize_tick(12.0), quantize_tick(35.0)), (0, 24, 24)); }
#[test] fn samples_per_tick_at_120() { assert_eq!(samples_per_tick(48_000.0, 120.0), 250.0); }
// scale.rs
#[test] fn snap_keeps_in_scale_notes() { assert_eq!(snap_to_scale(64, 0, Scale::Major), 64); }
#[test] fn snap_ties_go_down() { assert_eq!(snap_to_scale(61, 0, Scale::Major), 60); }
#[test] fn snap_respects_root() { assert_eq!(snap_to_scale(70, 9, Scale::Minor), 69); }
#[test] fn chromatic_never_snaps() { assert_eq!(snap_to_scale(61, 0, Scale::Chromatic), 61); }
#[test] fn triads_are_diatonic() {
    assert_eq!(triad(60, 0, Scale::Major), [60, 64, 67]); assert_eq!(triad(62, 0, Scale::Major), [62, 65, 69]);
    assert_eq!(triad(69, 9, Scale::Minor), [69, 72, 76]);
}
#[test] fn triad_without_scale_is_major() { assert_eq!(triad(61, 0, Scale::Chromatic), [61, 65, 68]); }
#[test] fn pentatonic_triads_use_parent_scale() { assert_eq!(triad(62, 0, Scale::MajorPentatonic), [62, 65, 69]); }
#[test] fn triad_snaps_its_root_first() { assert_eq!(triad(61, 0, Scale::Major), [60, 64, 67]); }
```

- [ ] **Step 3: Run the tests and confirm they fail**

Run: `cargo test music` → expect compile errors ("cannot find function").

- [ ] **Step 4: Implement**

- **Swing:** piecewise-linear inside each 48-tick eighth note. The second sixteenth moves from tick 24 to `24 + 12·swing`, and the eighth boundaries stay fixed. `unswing_tick` is the exact inverse.
- **Triad:** snap the pitch first. Then take scale degrees i, i+2 and i+4 of the chord scale, wrapping up an octave as needed. The chord scale is Major for Major and MajorPentatonic, Minor for Minor, MinorPentatonic and Blues, and Dorian for Dorian. Chromatic gives `[p, p+4, p+7]`. Clamp every note to 127.

- [ ] **Step 5: Run the tests and confirm they pass**

Run: `cargo test music` → all pass.

- [ ] **Step 6: Commit**

`git add -A && git commit -m "feat: timing and scale math" -m "Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"`

---

### Task 2: Project model, pattern edits, undo history

**Files:**
- Create: `src/project/{mod.rs,model.rs,edit.rs,history.rs}`

**Interfaces:**
- Consumes: `Scale`, `TICKS_PER_BAR`, `TICKS_PER_STEP` (Task 1)
- Produces:
```rust
// project::model
pub const NORMAL_VELOCITY: f32 = 0.8;
pub const ACCENT_VELOCITY: f32 = 1.0;
pub const PRESET_COUNTS: [usize; 4] = [5, 4, 4, 3];   // Chords, Lead, Bass presets; Drums kits
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TrackId { Chords, Lead, Bass, Drums }        // index 0..=3 in this order
impl TrackId { pub const ALL: [TrackId; 4]; pub fn index(self) -> usize; pub fn name(self) -> &'static str; pub fn is_synth(self) -> bool; }
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Note { pub start: u32, pub len: u32, pub pitch: u8, pub velocity: f32 }   // drums: pitch = drum index 0..8
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Pattern { notes: Vec<Note> }
impl Pattern {
    pub fn notes(&self) -> &[Note];
    pub fn insert(&mut self, note: Note);   // keeps (start, pitch) order; replaces a note with the same start and pitch
    pub fn find(&self, start: u32, pitch: u8) -> Option<usize>;
    pub fn remove_at(&mut self, idx: usize) -> Note;
    pub fn move_note(&mut self, idx: usize, start: u32, pitch: u8, loop_ticks: u32) -> usize;  // clamps start so the note fits; returns new index
    pub fn set_len(&mut self, idx: usize, len: u32, loop_ticks: u32);   // clamps to 1..=loop_ticks - start
    pub fn clear(&mut self);
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum LoopBars { One, #[default] Two, Four }
impl LoopBars { pub const ALL: [LoopBars; 3]; pub fn bars(self) -> u32; pub fn ticks(self) -> u32; }
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum DelayTime { Eighth, #[default] DottedEighth, Quarter }
impl DelayTime { pub const ALL: [DelayTime; 3]; pub fn beats(self) -> f32; pub fn name(self) -> &'static str; }  // 0.5, 0.75, 1.0
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct TrackParams { pub volume: f32, pub filter: f32, pub reverb: f32, pub delay: f32,
                         pub attack: f32, pub release: f32, pub tune: f32, pub decay: f32, pub muted: bool }
// all 0..=1 except filter -1..=1; attack/release/tune/decay: 0.5 = the preset's own value
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct GlobalFx { pub delay_time: DelayTime, pub feedback: f32, pub master: f32 }   // feedback 0..=0.9
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TrackState { pub preset: usize, pub params: TrackParams, pub pattern: Pattern }
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)] #[serde(default)]
pub struct Project { pub version: u32, pub tempo_bpm: f32, pub swing: f32, pub root: u8, pub scale: Scale,
                     pub chord_mode: bool, pub quantize: bool, pub metronome: bool, pub loop_bars: LoopBars,
                     pub fx: GlobalFx, pub tracks: [TrackState; 4] }
impl Project { pub fn track(&self, id: TrackId) -> &TrackState; pub fn track_mut(&mut self, id: TrackId) -> &mut TrackState;
               pub fn loop_ticks(&self) -> u32; pub fn note_state(&self) -> NoteState; pub fn restore(&mut self, s: NoteState); }
// project::edit
pub fn cycle_drum_step(pattern: &mut Pattern, step: u32, drum: u8);   // off → NORMAL → ACCENT → off
pub fn resize_loop(state: &mut NoteState, to: LoopBars);              // longer: repeat content; shorter: drop notes past the end, clamp lengths
// project::history
#[derive(Clone, Debug, PartialEq)] pub struct NoteState { pub loop_bars: LoopBars, pub patterns: [Pattern; 4] }
#[derive(Default)] pub struct History { /* undo, redo stacks */ }
impl History { pub const LIMIT: usize = 200;
               pub fn checkpoint(&mut self, current: &NoteState);                 // push current, clear redo, drop oldest past LIMIT
               pub fn undo(&mut self, current: &NoteState) -> Option<NoteState>;  // pushes current onto redo
               pub fn redo(&mut self, current: &NoteState) -> Option<NoteState>;
               pub fn undo_len(&self) -> usize; }
```

`Project::default()` (these are Claude's calls; Task 18 may retune the levels):
- version 1, tempo 110, swing 0, root 0 (C), Chromatic, `chord_mode` true, `quantize` true, `metronome` false, two bars.
- fx: `{ DottedEighth, feedback 0.4, master 0.8 }`.
- Every track: preset 0. Params: volume 0.7, filter 0, reverb 0, delay 0, attack/release/tune/decay 0.5, not muted.
- Per-track overrides: Chords reverb 0.25. Lead reverb 0.15 and delay 0.2. Drums volume 0.8 and reverb 0.1.
- **Starter beat** on Drums, in each of the two bars: kick (0) on steps 0, 4, 8 and 12; clap (2) on steps 4 and 12; closed hat (3) on steps 2, 6, 10 and 14. Every hit is one step long at `NORMAL_VELOCITY`.

- [ ] **Step 1: Write the failing tests** (helpers: `n(start, pitch)` = `Note { start, len: 24, pitch, velocity: 0.8 }`, and `state(bars, note)` = a `NoteState` with that note in `patterns[0]`)

```rust
// model.rs
#[test] fn default_project_has_starter_beat() {
    let p = Project::default();
    let count = |d| p.track(TrackId::Drums).pattern.notes().iter().filter(|x| x.pitch == d).count();
    assert_eq!(p.loop_bars, LoopBars::Two);
    assert_eq!((count(0), count(2), count(3)), (8, 4, 8));
    for t in [TrackId::Chords, TrackId::Lead, TrackId::Bass] { assert!(p.track(t).pattern.notes().is_empty()); }
}
#[test] fn insert_sorts_and_replaces() {
    let mut p = Pattern::default();
    p.insert(n(48, 60)); p.insert(n(0, 64)); p.insert(n(0, 60)); p.insert(Note { velocity: 1.0, ..n(48, 60) });
    let keys: Vec<_> = p.notes().iter().map(|x| (x.start, x.pitch)).collect();
    assert_eq!(keys, [(0, 60), (0, 64), (48, 60)]); assert_eq!(p.notes()[2].velocity, 1.0);
}
#[test] fn move_and_resize_stay_inside_loop() {
    let mut p = Pattern::default(); p.insert(Note { len: 48, ..n(0, 60) });
    let i = p.move_note(0, 380, 62, 384); assert_eq!((p.notes()[i].start, p.notes()[i].pitch), (336, 62));
    p.set_len(i, 999, 384); assert_eq!(p.notes()[i].len, 48);
    p.set_len(i, 0, 384); assert_eq!(p.notes()[i].len, 1);
}
#[test] fn loop_bar_ticks() { assert_eq!(LoopBars::ALL.map(|b| b.ticks()), [384, 768, 1536]); }
// edit.rs
#[test] fn drum_step_cycles_off_normal_accent_off() {
    let mut p = Pattern::default();
    cycle_drum_step(&mut p, 3, 1); assert_eq!(p.notes(), &[Note { start: 72, len: 24, pitch: 1, velocity: 0.8 }]);
    cycle_drum_step(&mut p, 3, 1); assert_eq!(p.notes()[0].velocity, 1.0);
    cycle_drum_step(&mut p, 3, 1); assert!(p.notes().is_empty());
}
#[test] fn lengthening_loop_repeats_content() {
    let mut s = state(LoopBars::One, n(0, 60)); resize_loop(&mut s, LoopBars::Four);
    assert_eq!(s.patterns[0].notes().iter().map(|x| x.start).collect::<Vec<_>>(), [0, 384, 768, 1152]);
    assert_eq!(s.loop_bars, LoopBars::Four);
}
#[test] fn shortening_loop_drops_and_clamps() {
    let mut s = state(LoopBars::Two, Note { len: 48, ..n(360, 60) }); s.patterns[0].insert(n(400, 62));
    resize_loop(&mut s, LoopBars::One);
    assert_eq!(s.patterns[0].notes(), &[Note { len: 24, ..n(360, 60) }]);
}
// history.rs  (a = state with one note, b = state with two notes)
#[test] fn undo_then_redo_round_trips() { let mut h = History::default(); h.checkpoint(&a); assert_eq!(h.undo(&b), Some(a.clone())); assert_eq!(h.redo(&a), Some(b)); }
#[test] fn checkpoint_clears_redo() { let mut h = History::default(); h.checkpoint(&a); h.undo(&b); h.checkpoint(&a); assert_eq!(h.redo(&a), None); }
#[test] fn empty_history_undoes_nothing() { assert_eq!(History::default().undo(&a), None); }
#[test] fn history_is_capped() { let mut h = History::default(); for _ in 0..250 { h.checkpoint(&a); } assert_eq!(h.undo_len(), 200); }
```

- [ ] **Step 2: Run** `cargo test project` → fails (types missing).
- [ ] **Step 3: Implement** the interfaces above. `Pattern::insert` uses binary search on `(start, pitch)`.
- [ ] **Step 4: Run** `cargo test project` → all pass.
- [ ] **Step 5: Commit** `feat: project model, pattern edits, undo history`

---

### Task 3: Save and load

**Files:**
- Create: `src/project/file.rs`

**Interfaces:**
- Consumes: `Project`, `PRESET_COUNTS`, `Pattern::insert` (Task 2)
- Produces:
```rust
pub const FILE_EXTENSION: &str = "groove";
pub fn save(project: &Project, path: &Path) -> anyhow::Result<()>;  // pretty JSON to "<path>.tmp", then rename over path
pub fn load(path: &Path) -> anyhow::Result<Project>;                // parse, then sanitize
pub fn sanitize(project: &mut Project);
```

Sanitize rules:
- Clamp tempo to 60..=200, swing to 0..=1, root to 0..=11, feedback to 0..=0.9, and master to 0..=1.
- Clamp every param to its range.
- A preset index at or above `PRESET_COUNTS[track]` becomes 0.
- Remove notes with pitch above 127, drum notes with pitch 8 or more, and notes starting at or past the loop end.
- Clamp `len` to 1..=loop_ticks - start, and velocity to 0..=1.
- Rebuild each pattern through `insert`, so it ends up sorted.

- [ ] **Step 1: Write the failing tests** (each test makes its own `tempfile::tempdir()` and uses `path = dir.path().join("a.groove")`)

```rust
#[test] fn round_trip() { let mut p = Project::default(); p.tempo_bpm = 93.0; save(&p, &path).unwrap(); assert_eq!(load(&path).unwrap(), p); }
#[test] fn corrupt_file_is_an_error() { std::fs::write(&path, "not json").unwrap(); assert!(load(&path).is_err()); }
#[test] fn missing_file_is_an_error() { assert!(load(&dir.path().join("nope.groove")).is_err()); }
#[test] fn missing_fields_use_defaults() {
    std::fs::write(&path, r#"{"version":1,"tempo_bpm":95.0}"#).unwrap();
    let p = load(&path).unwrap(); assert_eq!(p.tempo_bpm, 95.0); assert_eq!(p.tracks, Project::default().tracks);
}
#[test] fn out_of_range_values_are_sanitized() {
    let mut v = serde_json::to_value(Project::default()).unwrap();
    v["tempo_bpm"] = 999.0.into(); v["tracks"][0]["preset"] = 42.into();
    v["tracks"][3]["pattern"]["notes"] = serde_json::json!([
        {"start":0,"len":24,"pitch":12,"velocity":0.8}, {"start":5000,"len":24,"pitch":0,"velocity":0.8},
        {"start":24,"len":24,"pitch":1,"velocity":3.0}]);
    std::fs::write(&path, v.to_string()).unwrap();
    let p = load(&path).unwrap();
    assert_eq!((p.tempo_bpm, p.tracks[0].preset), (200.0, 0));
    assert_eq!(p.track(TrackId::Drums).pattern.notes(), &[Note { start: 24, len: 24, pitch: 1, velocity: 1.0 }]);
}
```

- [ ] **Step 2: Run** `cargo test project::file` → fails.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `cargo test project::file` → passes.
- [ ] **Step 5: Commit** `feat: save and load projects`

---

### Task 4: Recorder

**Files:**
- Create: `src/record/{mod.rs,recorder.rs}`

**Interfaces:**
- Consumes: `Project`, `History`, `NoteState`, `Pattern::insert`, `NORMAL_VELOCITY` (Task 2); `unswing_tick`, `quantize_tick`, `TICKS_PER_STEP` (Task 1)
- Produces:
```rust
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RawPlay { pub track: TrackId, pub pitch: u8, pub on: bool, pub abs_tick: f64 }  // ticks since play started; negative during count-in
#[derive(Clone, Copy, Debug)] pub struct RecordCtx { pub loop_ticks: u32, pub quantize: bool, pub swing: f32 }
impl RecordCtx { pub fn from_project(p: &Project) -> Self; }
#[derive(Default)] pub struct Recorder { /* open notes, last checkpoint cycle */ }
impl Recorder {
    pub const EARLY_GRACE_TICKS: f64 = 12.0;
    pub fn begin_session(&mut self);     // forget open notes and the checkpoint cycle
    pub fn reset_checkpoint(&mut self);  // after undo/redo: next recorded note starts a new undo step
    pub fn handle(&mut self, ev: RawPlay, ctx: &RecordCtx, project: &mut Project, history: &mut History);
    pub fn flush(&mut self, abs_tick: f64, ctx: &RecordCtx, project: &mut Project, history: &mut History);  // close open notes at abs_tick
}
```

Rules:
- **Note on.**
  - Ignore it if `abs_tick < -EARLY_GRACE_TICKS`, since that's the count-in.
  - With quantize on, a negative `abs_tick` counts as 0.
  - With quantize off, a negative `abs_tick` is ignored.
  - Otherwise remember the note as open.
- **Note off, or flush.**
  - `cycle = floor(on / loop)` and `pos = on − cycle·loop`.
  - `start = quantize ? quantize_tick(unswing_tick(pos)) : unswing_tick(pos).round()`.
  - If `start == loop`, use start 0 and count the note in `cycle + 1`.
  - Raw length is `off − on`. With quantize on: `max(24, nearest multiple of 24)`. With quantize off: `max(1, round)`. Then clamp to `loop − start`.
  - Before inserting, if this note's cycle differs from the last checkpointed cycle, call `history.checkpoint(&project.note_state())`.
  - Insert the note at `NORMAL_VELOCITY` into the track named in the event.
- A note off with no matching note on is ignored.

- [ ] **Step 1: Write the failing tests**

Helpers: `ctx(q, s)` = `RecordCtx { loop_ticks: 384, quantize: q, swing: s }`. `play(track, pitch, on, off, ctx)` sends the On and Off events. `notes(track)` returns that track's pattern notes. Every test starts from a `Project` with empty patterns and a fresh `History`.

```rust
#[test] fn quantized_note_lands_on_nearest_step() { play(Chords, 60, 50.0, 70.0, ctx(true,0.0)); assert_eq!(notes(Chords), [Note { start: 48, len: 24, pitch: 60, velocity: 0.8 }]); }
#[test] fn later_cycles_wrap_into_the_loop() { play(Chords, 60, 483.0, 500.0, ctx(true,0.0)); assert_eq!(notes(Chords)[0].start, 96); }
#[test] fn slightly_early_first_note_lands_on_beat_one() { play(Chords, 60, -5.0, 20.0, ctx(true,0.0)); assert_eq!(notes(Chords)[0].start, 0); }
#[test] fn notes_during_count_in_are_ignored() { play(Chords, 60, -100.0, -80.0, ctx(true,0.0)); assert!(notes(Chords).is_empty()); }
#[test] fn note_held_past_loop_end_is_clamped() { play(Chords, 60, 360.0, 500.0, ctx(true,0.0)); assert_eq!((notes(Chords)[0].start, notes(Chords)[0].len), (360, 24)); }
#[test] fn late_note_near_loop_end_wraps_to_beat_one() { play(Chords, 60, 380.0, 390.0, ctx(true,0.0)); assert_eq!(notes(Chords)[0].start, 0); }
#[test] fn unquantized_keeps_exact_timing() { play(Chords, 60, 50.0, 61.0, ctx(false,0.0)); assert_eq!((notes(Chords)[0].start, notes(Chords)[0].len), (50, 11)); }
#[test] fn unquantized_removes_swing() { play(Chords, 60, 36.0, 40.0, ctx(false,1.0)); assert_eq!(notes(Chords)[0].start, 24); }
#[test] fn quantize_follows_swung_grid() { play(Chords, 60, 35.0, 40.0, ctx(true,1.0)); assert_eq!(notes(Chords)[0].start, 24); }
#[test] fn one_undo_step_per_cycle() { play(Chords,60,0.,10.,c); play(Chords,62,100.,110.,c); play(Chords,64,400.,410.,c); assert_eq!(history.undo_len(), 2); }
#[test] fn checkpoint_is_taken_before_the_first_note() { play(Chords,60,0.,10.,c); assert!(history.undo(&project.note_state()).unwrap().patterns[0].notes().is_empty()); }
#[test] fn flush_closes_held_notes() { on(Chords, 60, 96.0); flush(150.0); assert_eq!((notes(Chords)[0].start, notes(Chords)[0].len), (96, 48)); }
#[test] fn off_without_on_is_ignored() { off(Chords, 60, 10.0); assert!(notes(Chords).is_empty()); assert_eq!(history.undo_len(), 0); }
#[test] fn notes_go_to_their_own_track() { play(Bass, 36, 0.0, 10.0, ctx(true,0.0)); assert_eq!(notes(Bass).len(), 1); assert!(notes(Chords).is_empty()); }
```

- [ ] **Step 2: Run** `cargo test record` → fails.
- [ ] **Step 3: Implement** using the rules above.
- [ ] **Step 4: Run** `cargo test record` → passes.
- [ ] **Step 5: Commit** `feat: recorder turns played notes into pattern notes`

---

### Task 5: DSP building blocks and knob mappings

**Files:**
- Create: `src/audio/{mod.rs,params.rs}`, `src/audio/dsp/{mod.rs,osc.rs,env.rs,filter.rs,delay.rs}`

**Interfaces:**
- Consumes: `DelayTime` (Task 2)
- Produces:
```rust
// audio::params
pub fn knob_scale(knob: f32) -> f32;     // 4^(2k−1): 0 → 0.25, 0.5 → 1, 1 → 4
pub fn volume_gain(knob: f32) -> f32;    // k²
#[derive(Clone, Copy, Debug, PartialEq)] pub enum FilterMode { Bypass, LowPass(f32), HighPass(f32) }
pub fn filter_mode(knob: f32) -> FilterMode;  // |k| < 0.02 → Bypass; k < 0 → LowPass(20000·(100/20000)^|k|); k > 0 → HighPass(20·(8000/20)^k)
pub fn midi_to_hz(pitch: f32) -> f32;
// audio::dsp::osc
#[derive(Clone, Copy, Debug, PartialEq)] pub enum Wave { Sine, Triangle, Saw, Square }
#[derive(Clone, Copy, Default)] pub struct Osc { /* phase */ }
impl Osc { pub fn next(&mut self, wave: Wave, freq: f32, sample_rate: f32) -> f32; pub fn reset(&mut self); }   // PolyBLEP saw/square
pub struct Noise { /* xorshift state */ }
impl Noise { pub fn new(seed: u32) -> Self; pub fn next(&mut self) -> f32; }   // −1..=1
// audio::dsp::env
#[derive(Clone, Copy, Debug, PartialEq)] pub struct AdsrParams { pub attack: f32, pub decay: f32, pub sustain: f32, pub release: f32 }  // seconds; sustain 0..=1
#[derive(Clone, Copy, Default)] pub struct Adsr { /* stage, level */ }
impl Adsr { pub fn gate_on(&mut self); pub fn gate_off(&mut self); pub fn next(&mut self, p: &AdsrParams, sample_rate: f32) -> f32;
            pub fn is_idle(&self) -> bool; pub fn level(&self) -> f32; }
// linear attack, exponential decay/release, idle below 1e-4, retrigger starts from the current level
// audio::dsp::filter
#[derive(Clone, Copy, Default)] pub struct Svf { /* ic1eq, ic2eq */ }
pub struct SvfOut { pub low: f32, pub band: f32, pub high: f32 }
impl Svf { pub fn process(&mut self, x: f32, cutoff_hz: f32, q: f32, sample_rate: f32) -> SvfOut; }  // Simper/Cytomic trapezoidal SVF; cutoff clamped to 0.45·sr
#[derive(Clone, Copy, Default)] pub struct TrackFilter { /* Svf */ }
impl TrackFilter { pub const Q: f32 = 0.9; pub fn process(&mut self, x: f32, mode: FilterMode, sample_rate: f32) -> f32; }
// audio::dsp::delay
pub struct StereoDelay { /* two 2-second buffers, write index, feedback damping state */ }
impl StereoDelay { pub fn new(sample_rate: f32) -> Self;
                   pub fn process(&mut self, l: f32, r: f32, delay_samples: usize, feedback: f32) -> (f32, f32); }
// wet output only; ping-pong (each side's output feeds the other side's line); one-pole low-pass at about 5 kHz in the feedback path only
pub fn delay_samples(time: DelayTime, bpm: f32, sample_rate: f32) -> usize;
```

- [ ] **Step 1: Write the failing tests** (sample rate 48 000 unless stated)

```rust
// params.rs
#[test] fn knob_mappings() { assert_eq!((knob_scale(0.0), knob_scale(0.5), knob_scale(1.0)), (0.25, 1.0, 4.0)); assert_eq!(volume_gain(0.5), 0.25); }
#[test] fn filter_knob_mapping() {
    assert_eq!(filter_mode(0.0), FilterMode::Bypass); assert_eq!(filter_mode(0.01), FilterMode::Bypass);
    assert_eq!(filter_mode(-1.0), FilterMode::LowPass(100.0)); assert_eq!(filter_mode(1.0), FilterMode::HighPass(8000.0));
    match filter_mode(-0.5) { FilterMode::LowPass(hz) => assert!((1000.0..2000.0).contains(&hz)), m => panic!("{m:?}") }
}
#[test] fn a440() { assert_eq!(midi_to_hz(69.0), 440.0); }
// osc.rs
#[test] fn sine_440_has_880_zero_crossings_per_second() { /* count sign changes over 48 000 samples */ assert!((878..=882).contains(&crossings)); }
#[test] fn saw_and_square_stay_bounded() { /* 2 kHz for 1 s */ assert!(max_abs <= 1.2); }
#[test] fn noise_is_bounded_and_centred() { /* 48 000 samples */ assert!(max_abs <= 1.0 && mean.abs() < 0.02); }
// env.rs  (attack 0.01, decay 0.1, sustain 0.7, release 0.1)
#[test] fn attack_reaches_peak_on_time() { /* gate_on */ assert!(level_at(240) <= 0.6); assert!(level_at(480) >= 0.99); }
#[test] fn release_reaches_idle() { /* gate_on, 0.2 s, gate_off, 0.5 s */ assert!(env.is_idle()); }
#[test] fn retrigger_does_not_jump() { /* gate_on at level ≈ 0.3 mid-release */ assert!(next_10_samples_max_step < 0.05); }
// filter.rs  (q 0.707; skip 1 000 samples of settling before measuring RMS ratio out/in)
#[test] fn lowpass_cuts_highs() { assert!(rms_ratio_low(10_000.0, 500.0) < 0.1); }
#[test] fn lowpass_passes_lows() { assert!(rms_ratio_low(100.0, 500.0) > 0.89); }
#[test] fn highpass_cuts_lows() { assert!(rms_ratio_high(100.0, 2_000.0) < 0.1); }
#[test] fn stable_at_extreme_settings() { /* 44.1 kHz, cutoff 22 kHz, q 10, 10 000 noise samples */ assert!(all_finite); }
#[test] fn bypass_passes_signal_unchanged() { assert_eq!(TrackFilter::default().process(0.3, FilterMode::Bypass, 48_000.0), 0.3); }
// delay.rs
#[test] fn first_echo_lands_on_time() { /* impulse on left, delay 1000, feedback 0.5 */ assert!((out_l[1000] - 1.0).abs() < 1e-6); assert!(out_l[..1000].iter().all(|x| *x == 0.0)); }
#[test] fn second_echo_ping_pongs_with_feedback() { let e: f32 = out_r[2000..2200].iter().sum(); assert!((0.45..=0.55).contains(&e)); }
#[test] fn feedback_decays() { /* feedback 0.9, impulse, 10 s */ assert!(energy_last_half_second < energy_first_half_second); }
#[test] fn delay_follows_tempo() { assert_eq!(delay_samples(DelayTime::DottedEighth, 120.0, 48_000.0), 18_000); }
```

- [ ] **Step 2: Run** `cargo test audio` → fails.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `cargo test audio` → passes.
- [ ] **Step 5: Commit** `feat: oscillators, envelopes, filters, delay, knob mappings`

---

### Task 6: Synth voices, tracks and presets

**Files:**
- Create: `src/audio/synth/{mod.rs,presets.rs,voice.rs,track.rs}`, `examples/render_presets.rs`

**Interfaces:**
- Consumes: `Osc`, `Wave`, `Noise`, `Adsr`, `AdsrParams`, `Svf`, `knob_scale`, `midi_to_hz` (Task 5); `TrackId`, `PRESET_COUNTS` (Task 2)
- Produces:
```rust
// presets
#[derive(Clone, Copy, Debug)] pub struct Fm { pub ratio: f32, pub index: f32, pub index_decay: f32 }
#[derive(Clone, Copy, Debug)] pub struct SynthPreset {
    pub name: &'static str, pub osc1: Wave, pub osc2: Wave, pub osc2_semitones: f32, pub osc2_detune_cents: f32,
    pub osc_mix: f32, pub sub_level: f32, pub noise_level: f32,
    pub fm: Option<Fm>,   // Some → 2-operator FM (sine carrier, sine modulator); the osc fields are ignored
    pub cutoff_hz: f32, pub resonance: f32, pub filter_env_hz: f32, pub filter_env: AdsrParams, pub amp_env: AdsrParams,
    pub glide: f32,       // seconds; used by mono tracks for legato notes
    pub gain: f32 }
pub fn presets_for(track: TrackId) -> &'static [SynthPreset];   // empty slice for Drums
// track  (voice.rs holds a pub(super) SynthVoice)
pub const POLY_VOICES: usize = 8;
pub struct SynthTrack { /* [SynthVoice; 8], mono flag, note stack, preset, shape knobs, sample rate */ }
impl SynthTrack {
    pub fn new(track: TrackId, sample_rate: f32) -> Self;   // Chords: poly; Lead and Bass: mono, last-note priority
    pub fn set_preset(&mut self, idx: usize);
    pub fn set_shape(&mut self, attack_knob: f32, release_knob: f32);   // multiplies the preset's amp attack/release by knob_scale
    pub fn note_on(&mut self, pitch: u8, velocity: f32);
    pub fn note_off(&mut self, pitch: u8);
    pub fn all_off(&mut self);   // gate off every voice
    pub fn render(&mut self) -> f32;
    pub fn active_voices(&self) -> usize;
    pub fn sounding_pitches(&self) -> [Option<u8>; POLY_VOICES];
    pub fn gated_pitch(&self) -> Option<u8>;   // mono: the pitch currently held
}
```

Preset names are fixed by the spec. Parameter values are the builder's call, and Task 18 tunes them by ear:
- Chords: `Warm Pad`, `E-Piano` (FM), `Pluck`, `Organ`, `Strings`
- Lead: `Saw Lead`, `Square Lead`, `Soft Sine`, `Acid Lead`
- Bass: `Sub Bass`, `Acid Bass`, `Pluck Bass`, `FM Bass`

**Voice stealing** (poly): pick a free voice, else the voice already playing that pitch, else the oldest released voice, else the oldest voice. **Mono:** keep a fixed 16-slot note stack. When a new note arrives while another is held and the preset's `glide > 0`, glide to it without retriggering the envelopes.

- [ ] **Step 1: Write the failing tests**

```rust
#[test] fn preset_names() {
    let names = |t| presets_for(t).iter().map(|p| p.name).collect::<Vec<_>>();
    assert_eq!(names(Chords), ["Warm Pad", "E-Piano", "Pluck", "Organ", "Strings"]);
    assert_eq!(names(Lead), ["Saw Lead", "Square Lead", "Soft Sine", "Acid Lead"]);
    assert_eq!(names(Bass), ["Sub Bass", "Acid Bass", "Pluck Bass", "FM Bass"]);
    for t in [Chords, Lead, Bass] { assert_eq!(presets_for(t).len(), PRESET_COUNTS[t.index()]); }
}
#[test] fn poly_uses_one_voice_per_note() { /* Chords: on 60, 64, 67 */ assert_eq!(tr.active_voices(), 3); }
#[test] fn ninth_note_steals_oldest() { /* Chords: on 60..=68 */ assert_eq!(tr.active_voices(), 8); let p = tr.sounding_pitches(); assert!(!p.contains(&Some(60)) && p.contains(&Some(68))); }
#[test] fn mono_returns_to_held_note() { /* Bass: on 36, on 43 */ assert_eq!(tr.gated_pitch(), Some(43)); tr.note_off(43); assert_eq!(tr.gated_pitch(), Some(36)); tr.note_off(36); assert_eq!(tr.gated_pitch(), None); }
#[test] fn note_off_for_unheld_pitch_is_ignored() { /* Chords: on 60, off 61, render 0.2 s */ assert_eq!(tr.active_voices(), 1); assert!(peak_of_last_10ms > 0.001); }
#[test] fn every_preset_is_finite_and_bounded_under_a_full_chord() {
    // for each synth track and preset: note_on 48, 51, … 69 (8 notes; mono keeps the last), render 1 s
    assert!(all_finite); assert!(peak <= 1.5); assert!(peak >= 0.05);
}
#[test] fn all_off_goes_silent() { /* chord, 0.2 s, all_off, 3 s */ assert!(peak_of_last_100ms < 0.001); }
#[test] fn attack_knob_changes_attack() { /* Warm Pad, note 60: RMS of first 50 ms with set_shape(0.0, 0.5) > with set_shape(1.0, 0.5) */ }
```

- [ ] **Step 2: Run** `cargo test synth` → fails.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `cargo test synth` → passes.
- [ ] **Step 5: Write `examples/render_presets.rs`.** It renders every synth preset to `target/renders/<track>-<preset-kebab>.wav` (48 kHz, mono, 16-bit, 4 s) using `hound`. Chords play C, Am, F, G at one chord per second. Lead plays an 8-note C-major phrase. Bass plays C, A, F, G roots in eighth notes. Run `cargo run --example render_presets` and confirm it lists 13 files. Listening waits for Task 18, because Claude can't hear the output.
- [ ] **Step 6: Commit** `feat: synth voices, tracks and presets`

---

### Task 7: Drum kits, drum track and metronome

**Files:**
- Create: `src/audio/drums/{mod.rs,kits.rs,voice.rs,track.rs}`, `src/audio/metronome.rs`
- Modify: `examples/render_presets.rs`

**Interfaces:**
- Consumes: `Osc`, `Noise`, `Svf`, `knob_scale` (Task 5); `PRESET_COUNTS` (Task 2)
- Produces:
```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq)] pub enum DrumKind { Kick, Snare, Clap, ClosedHat, OpenHat, LowTom, HighTom, Cowbell }
pub const DRUM_KINDS: [DrumKind; 8];   // this order = drum index 0..8 = keys A S D F G H J K = grid rows top to bottom
impl DrumKind { pub fn name(self) -> &'static str; }
#[derive(Clone, Copy, Debug)] pub struct DrumSound { pub tune_hz: f32, pub decay: f32, pub tone: f32, pub noise: f32, pub drive: f32 }
#[derive(Clone, Copy, Debug)] pub struct DrumKit { pub name: &'static str, pub sounds: [DrumSound; 8], pub crush: f32 }  // crush > 0: sample-rate/bit reduction on the drum bus
pub fn kits() -> &'static [DrumKit];   // "808", "Tight", "Lo-fi"
pub struct DrumTrack { /* 8 voices, kit, shape knobs */ }
impl DrumTrack {
    pub fn new(sample_rate: f32) -> Self;
    pub fn set_kit(&mut self, idx: usize);
    pub fn set_shape(&mut self, tune_knob: f32, decay_knob: f32);   // tune ×2^(2k−1); decay ×knob_scale
    pub fn trigger(&mut self, drum: u8, velocity: f32);              // drum ≥ 8 ignored; ClosedHat chokes OpenHat with a ~5 ms fade
    pub fn all_off(&mut self);
    pub fn render(&mut self) -> f32;
    pub fn voice_level(&self, drum: u8) -> f32;
}
pub struct Metronome { /* blip */ }
impl Metronome { pub fn new(sample_rate: f32) -> Self; pub fn trigger(&mut self, accent: bool); pub fn render(&mut self) -> f32; }  // 30 ms sine blip: 1500 Hz accent, 1000 Hz normal
```

How each drum is synthesized:
- **Kick:** sine with a pitch drop.
- **Snare:** a tone plus high-passed noise.
- **Clap:** band-passed noise in three quick bursts, then a tail.
- **Closed and open hat:** high-passed noise, short and long.
- **Low and high tom:** sine with a pitch drop.
- **Cowbell:** two square waves at about 540 and 800 Hz, band-passed.

- [ ] **Step 1: Write the failing tests**

```rust
#[test] fn kit_names() { assert_eq!(kits().iter().map(|k| k.name).collect::<Vec<_>>(), ["808", "Tight", "Lo-fi"]); assert_eq!(kits().len(), PRESET_COUNTS[3]); }
#[test] fn every_drum_sound_is_audible_and_decays() {
    // for each kit, each drum 0..8: fresh track, set_kit, trigger(d, 1.0), render 2 s
    assert!(all_finite); assert!((0.1..=1.5).contains(&peak)); assert!(peak_of_last_100ms < 0.001);
}
#[test] fn closed_hat_chokes_open_hat() { /* trigger(4), 50 ms, trigger(3), 10 ms */ assert!(tr.voice_level(4) < 0.01); }
#[test] fn decay_knob_lengthens_sounds() { /* kick: energy in 200–600 ms with set_shape(0.5, 1.0) > with set_shape(0.5, 0.0) */ }
#[test] fn accent_is_louder() { /* kick peak at velocity 1.0 > at 0.8 */ }
#[test] fn unknown_drum_is_ignored() { /* trigger(9, 1.0), render 0.1 s */ assert!(all_zero); }
#[test] fn click_is_short() { /* trigger(true); first 50 ms peak > 0.1; next 10 ms peak < 0.001 */ }
```

- [ ] **Step 2: Run** `cargo test drums metronome` → fails.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `cargo test drums metronome` → passes.
- [ ] **Step 5: Extend the example** to write `drums-<kit>.wav`, a 2-bar beat that uses all 8 sounds. Run it and confirm it lists 16 files.
- [ ] **Step 6: Commit** `feat: drum kits, drum track, metronome`

---

### Task 8: Sequencer

**Files:**
- Create: `src/audio/sequencer.rs`

**Interfaces:**
- Consumes: `Pattern`, `TrackId` (Task 2); `swing_tick`, `samples_per_tick`, `TICKS_PER_QUARTER`, `TICKS_PER_BAR` (Task 1)
- Produces:
```rust
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SeqEvent { On { track: TrackId, pitch: u8, velocity: f32 }, Off { track: TrackId, pitch: u8 }, Click { accent: bool } }
pub type Scheduled = (usize, SeqEvent);   // (frame offset within the block, event)
pub struct Sequencer { /* transport, fixed array of active notes */ }
impl Sequencer {
    pub const MAX_ACTIVE: usize = 128;
    pub fn new(sample_rate: f32) -> Self;   // stopped, 120 BPM, swing 0, loop 768 ticks
    pub fn set_tempo(&mut self, bpm: f32); pub fn set_swing(&mut self, swing: f32); pub fn set_loop_ticks(&mut self, ticks: u32);
    pub fn play(&mut self, count_in: bool);             // abs tick = −384 with count-in, else 0
    pub fn stop(&mut self, out: &mut Vec<Scheduled>);  // Off at offset 0 for every active note
    pub fn is_playing(&self) -> bool; pub fn abs_tick(&self) -> f64;
    pub fn advance(&mut self, frames: usize, patterns: &[Box<Pattern>; 4], muted: [bool; 4], metronome: bool, out: &mut Vec<Scheduled>);
}
```

Rules:
- `advance` does nothing while stopped.
- A block covers ticks `[t0, t1)`.
- A note fires at `cycle·loop + swing_tick(start)` for each cycle that overlaps the block, but only when that tick is ≥ 0 and `start < loop_ticks`. Its Off comes `len` ticks later.
- Patterns are silent while the abs tick is negative.
- Clicks come every 96 ticks when the metronome is on, and always during the count-in. A click is accented on bar starts.
- Muted tracks schedule no Ons, but pending Offs still fire.
- `out` is sorted by offset, with Offs before Ons at the same offset, using `sort_unstable_by`.
- Never push past `out.capacity()`.

- [ ] **Step 1: Write the failing tests**

At 48 000 Hz and 120 BPM there are 250 frames per tick, so a 1-bar loop is 96 000 frames. The helper `run(seq, patterns, frames, block)` collects `(absolute frame, event)`, using a block size of 128 unless stated.

```rust
#[test] fn plays_note_at_exact_frame() { /* note at tick 96 */ assert_eq!(first_on_frame, 24_000); }
#[test] fn note_off_after_length() { /* note at 96, len 24 */ assert_eq!(first_off_frame, 30_000); }
#[test] fn loop_repeats() { /* loop 384, note at 0, 3 bars */ assert_eq!(on_frames, [0, 96_000, 192_000]); }
#[test] fn count_in_clicks_then_plays() { /* play(true), metronome off, note at 0 */
    assert_eq!(click_frames, [0, 24_000, 48_000, 72_000]); assert_eq!(click_accents, [true, false, false, false]); assert_eq!(first_on_frame, 96_000); }
#[test] fn metronome_clicks_every_beat() { /* 1 bar, metronome on */ assert_eq!(click_accents, [true, false, false, false]); }
#[test] fn swing_delays_offbeat_sixteenths() { /* swing 1.0, note at 24 */ assert_eq!(first_on_frame, 9_000); }
#[test] fn muted_track_schedules_nothing() { assert!(ons.is_empty()); }
#[test] fn tempo_change_mid_play_fires_each_note_once() {
    // loop 384; notes at 0, 96, 192, 288 with pitches 60..=63; run 96_000 frames at 120; set_tempo(90); run 256_000 frames
    for p in 60..=63 { assert_eq!(on_count(p), 3); }
}
#[test] fn notes_beyond_loop_end_never_fire() { /* loop 384, note at 500, 3 bars */ assert!(ons.is_empty()); }
#[test] fn stop_releases_active_notes() { /* note at 0 len 384, run 1_000 frames, stop */ assert!(stop_out.contains(&(0, SeqEvent::Off { track: Chords, pitch: 60 }))); }
#[test] fn offs_come_before_ons_at_the_same_frame() { /* same pitch at 0 and 24, len 24 */ assert!(index_of_off_at_6000 < index_of_on_at_6000); }
#[test] fn block_offsets_are_exact() { /* note at tick 96, block 128 */ assert_eq!((block_start, offset), (23_936, 64)); }
```

- [ ] **Step 2: Run** `cargo test sequencer` → fails.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `cargo test sequencer` → passes.
- [ ] **Step 5: Commit** `feat: sample-accurate sequencer with swing, count-in, metronome`

---

### Task 9: Audio engine, commands and project sync

**Files:**
- Create: `src/audio/{protocol.rs,engine.rs,sync.rs}`

**Interfaces:**
- Consumes: `Sequencer`, `SeqEvent` (Task 8); `SynthTrack` (Task 6); `DrumTrack`, `Metronome` (Task 7); `TrackFilter`, `StereoDelay`, `delay_samples`, `filter_mode`, `volume_gain` (Task 5); `RawPlay` (Task 4); project types (Task 2); `fundsp::prelude32::{reverb_stereo, limiter_stereo, AudioUnit}`
- Produces:
```rust
// protocol
#[derive(Debug, PartialEq)]
pub enum AudioCommand {
    NoteOn { track: TrackId, pitch: u8, velocity: f32, key_time: Option<std::time::Instant> },
    NoteOff { track: TrackId, pitch: u8 },
    AllLiveNotesOff,
    Play { count_in: bool }, Stop, SetRecording(bool), SetMetronome(bool),
    SetPattern { track: TrackId, pattern: Box<Pattern> }, SetLoopTicks(u32), SetTempo(f32), SetSwing(f32),
    SetTrackParams { track: TrackId, params: TrackParams }, SetPreset { track: TrackId, preset: usize }, SetGlobalFx(GlobalFx),
}
#[derive(Debug)] pub enum AudioEvent { Played(RawPlay), LatencySample { queue_ms: f32 }, Garbage(Box<Pattern>) }
pub const COMMAND_CAPACITY: usize = 1024;
pub const EVENT_CAPACITY: usize = 1024;
// engine
pub struct Engine { /* everything the audio thread owns */ }
impl Engine {
    pub fn new(sample_rate: f32, commands: rtrb::Consumer<AudioCommand>, events: rtrb::Producer<AudioEvent>,
               playhead: std::sync::Arc<std::sync::atomic::AtomicU64>) -> Self;
    pub fn render(&mut self, out: &mut [f32], channels: usize);   // interleaved
}
// sync
pub fn full_sync(project: &Project, out: &mut Vec<AudioCommand>);   // 5 global + 3 per track = 17 commands
pub fn diff_commands(prev: &Project, next: &Project, out: &mut Vec<AudioCommand>);
```

**Engine rules:**
- **Setup.** `Engine::new` builds `reverb_stereo(20.0, 2.5, 0.5)`, boxed as `dyn AudioUnit`, and `limiter_stereo(0.005, 0.1)`. It sets their sample rates and reserves `scratch: Vec<Scheduled>` with capacity 512.
- **Commands first.** `render` drains every pending command before rendering:
  - NoteOn and NoteOff go straight to the track. While recording and playing, they also push `Played` with the current abs tick.
  - A NoteOn that carries `key_time` also pushes `LatencySample { queue_ms }`, measured as now minus `key_time`.
  - `SetPattern` swaps the pattern in and pushes the old box back as `Garbage`. If the event queue is full, `std::mem::forget` the old box rather than freeing it on the audio thread.
  - `SetPreset` goes to `set_preset` on synth tracks and `set_kit` on drums.
  - `SetTrackParams` goes to `set_shape(attack, release)` on synth tracks and `set_shape(tune, decay)` on drums.
  - `AllLiveNotesOff` calls `all_off` on every track.
  - Stop calls `seq.stop` and applies the resulting Offs.
- **Then the sequencer.** Call `seq.advance(...)` into `scratch`.
- **Then each frame.**
  - Apply the events due at that frame. Drums ignore Off.
  - Each track's sample goes through `TrackFilter` with `filter_mode`, then is multiplied by `volume_gain`. A muted track contributes 0. Mono becomes stereo.
  - The delay send runs `StereoDelay` at `delay_samples(fx.delay_time, bpm)` with `fx.feedback`. The delay's output also feeds the reverb at 0.3, alongside the reverb sends.
  - Sum the dry signal, delay and reverb. Multiply by `fx.master`, run the limiter, and clamp to ±1.
  - Channels 0 and 1 are L and R. Any other channels are 0.
- **Finally,** store the playhead as `abs_tick().to_bits()`.

**Sync rules:**
- `diff_commands` emits only the commands whose source fields changed.
- Scale, root, chord mode and quantize live on the UI side only. Changing them emits nothing.

- [ ] **Step 1: Write the failing tests**

Helpers: `engine()` returns `(Engine, Producer<AudioCommand>, Consumer<AudioEvent>, Arc<AtomicU64>)` at 48 kHz. `render_secs(&mut e, s, channels)` returns interleaved samples rendered in 128-frame blocks.

```rust
// engine.rs
#[test] fn silent_until_something_plays() { assert!(render_secs(&mut e, 0.5, 2).iter().all(|x| *x == 0.0)); }
#[test] fn live_note_sounds_and_releases() { /* NoteOn Chords 60, 0.1 s → peak > 0.01; NoteOff, 3 s */ assert!(peak_of_last_100ms < 0.001); }
#[test] fn sequenced_drums_play_after_play() { /* SetPattern Drums [kick at 0], Play{count_in:false}, 0.1 s */ assert!(peak > 0.05); }
#[test] fn recording_reports_played_notes() {
    /* SetRecording(true), Play{false}, render one block, NoteOn Chords 60, render one block */
    let p = played_events(); assert_eq!((p[0].track, p[0].pitch, p[0].on), (TrackId::Chords, 60, true)); assert!((0.0..2.0).contains(&p[0].abs_tick));
}
#[test] fn not_recording_reports_nothing() { assert!(played_events().is_empty()); }
#[test] fn replaced_pattern_comes_back_as_garbage() { /* two SetPattern for Bass */ assert!(matches!(ev.pop(), Ok(AudioEvent::Garbage(_)))); }
#[test] fn muted_track_is_silent() { /* SetTrackParams Chords muted, NoteOn Chords 60 */ assert!(all_zero); }
#[test] fn output_never_exceeds_full_scale() {
    // every track: a note on every step (pitches spread); Chords also holds an 8-note live chord;
    // all volumes, reverb and delay sends at 1; fx feedback 0.9, master 1; Play; render 5 s
    assert!(all_finite); assert!(max_abs <= 1.0);
}
#[test] fn latency_sample_is_reported() { /* NoteOn with key_time: Some(Instant::now()) */ assert!(matches!(ev, AudioEvent::LatencySample { queue_ms } if queue_ms >= 0.0)); }
#[test] fn playhead_advances() { /* SetTempo(120), Play, 1 s */ assert!((f64::from_bits(playhead.load(Relaxed)) - 192.0).abs() < 1.0); }
#[test] fn extra_channels_are_zero() { /* channels 4, NoteOn */ assert!(ch2_and_ch3_all_zero && ch0_nonzero && ch1_nonzero); }
#[test] fn stop_releases_sequenced_notes() { /* long Chords note in pattern, Play, 0.2 s, Stop, 3 s */ assert!(peak_of_last_100ms < 0.001); }
// sync.rs
#[test] fn full_sync_covers_everything() { let mut out = vec![]; full_sync(&Project::default(), &mut out); assert_eq!(out.len(), 17); }
#[test] fn identical_projects_emit_nothing() { assert!(diff(&p, &p).is_empty()); }
#[test] fn tempo_change_emits_set_tempo() { q.tempo_bpm = 120.0; assert_eq!(diff(&p, &q), [AudioCommand::SetTempo(120.0)]); }
#[test] fn one_pattern_change_emits_one_set_pattern() { /* add a Bass note */ assert!(matches!(diff(&p, &q)[..], [AudioCommand::SetPattern { track: TrackId::Bass, .. }])); }
#[test] fn param_and_preset_changes() { /* Lead volume 0.3 and preset 2 */ assert_eq!(diff(&p, &q).len(), 2); }
#[test] fn scale_and_input_settings_emit_nothing() { q.scale = Scale::Major; q.root = 2; q.chord_mode = false; q.quantize = false; assert!(diff(&p, &q).is_empty()); }
```

- [ ] **Step 2: Run** `cargo test engine sync` → fails.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `cargo test` → all pass.
- [ ] **Step 5: Commit** `feat: audio engine, command protocol, project sync`

---

### Task 10: Laptop keyboard input

**Files:**
- Create: `src/input/{mod.rs,keymap.rs,live.rs}`

**Interfaces:**
- Consumes: `TrackId` (Task 2); `Scale`, `snap_to_scale`, `triad` (Task 1); `eframe::egui::{Key, Modifiers}`
- Produces:
```rust
// keymap
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum KeyAction { Note(u8), OctaveDown, OctaveUp, SelectTrack(TrackId), ToggleMute(TrackId), PlayStop, ToggleRecord, Undo, Redo, Save, Open }
pub fn map_key(key: Key, mods: Modifiers) -> Option<KeyAction>;
// Cmd shortcuts first (Cmd+Z Undo, Cmd+Shift+Z Redo, Cmd+S Save, Cmd+O Open), then Shift+1..4 mute, 1..4 select,
// Space, Enter, Z, X, and Note(0..=16) for A W S E D F T G Y H U J K O L P Semicolon
pub fn drum_for_offset(offset: u8) -> Option<u8>;   // white keys 0,2,4,5,7,9,11,12 → drums 0..=7
// live
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action { NoteOn { track: TrackId, pitch: u8 }, NoteOff { track: TrackId, pitch: u8 },
                  SelectTrack(TrackId), ToggleMute(TrackId), PlayStop, ToggleRecord, Undo, Redo, Save, Open }
#[derive(Clone, Copy, Debug)] pub struct PlayCtx { pub selected: TrackId, pub root: u8, pub scale: Scale, pub chord_mode: bool }
pub struct LiveInput { /* held: Vec<(Key, TrackId, Vec<u8>)>, octaves: [i8; 4] */ }
impl LiveInput {
    pub fn new() -> Self;   // octaves: Chords 4, Lead 5, Bass 2
    pub fn key(&mut self, key: Key, pressed: bool, repeat: bool, mods: Modifiers, ctx: &PlayCtx, out: &mut Vec<Action>);
    pub fn release_all(&mut self, out: &mut Vec<Action>);
    pub fn octave(&self, track: TrackId) -> i8;   // 0..=7
}
pub fn note_pitch(offset: u8, octave: i8) -> u8;  // 12·(octave + 1) + offset, max 127
```

Rules:
- Repeat events are ignored, and pressing a key that's already held is ignored.
- Non-note actions fire on press only.
- Pressing a note key records `(key, track, pitches)`. Releasing it emits NoteOff for exactly those pitches on that track.
- Snapping applies when the scale isn't Chromatic.
- Chord mode applies on the Chords track only.
- Drums ignore the octave.

- [ ] **Step 1: Write the failing tests**

Helpers: `press(k)` and `release(k)` with no modifiers. `ctx` defaults to Chords, root 0, Chromatic, chord mode off.

```rust
#[test] fn a_plays_c4_on_chords() { assert_eq!(press(A), [Action::NoteOn { track: Chords, pitch: 60 }]); }
#[test] fn sharps_and_upper_keys() { assert_eq!(pitch_of(W), 61); assert_eq!(pitch_of(K), 72); assert_eq!(pitch_of(Semicolon), 76); }
#[test] fn key_repeat_is_ignored() { press(A); assert!(key(A, true, /*repeat*/ true).is_empty()); }
#[test] fn release_goes_to_the_track_that_was_pressed() { press(A); ctx.selected = Lead; assert_eq!(release(A), [Action::NoteOff { track: Chords, pitch: 60 }]); }
#[test] fn release_ignores_octave_and_scale_changes() { press(W); press(X); ctx.scale = Scale::Major; assert_eq!(release(W), [Action::NoteOff { track: Chords, pitch: 61 }]); }
#[test] fn chord_mode_plays_and_releases_a_triad() { ctx.chord_mode = true; ctx.scale = Scale::Major; assert_eq!(on_pitches(press(A)), [60, 64, 67]); assert_eq!(off_pitches(release(A)), [60, 64, 67]); }
#[test] fn scale_snaps_played_notes() { ctx.scale = Scale::Major; assert_eq!(press(W), [Action::NoteOn { track: Chords, pitch: 60 }]); }
#[test] fn drums_use_white_keys() { ctx.selected = Drums; assert_eq!(press(A), [Action::NoteOn { track: Drums, pitch: 0 }]); assert_eq!(pitch_of(K), 7); assert!(press(W).is_empty()); }
#[test] fn release_all_stops_everything_held() { press(A); press(S); ctx.selected = Bass; press(D); assert_eq!(release_all(), [off(Chords, 60), off(Chords, 62), off(Bass, 40)]); }
#[test] fn command_shortcuts_dont_play_notes() { assert_eq!(cmd(S), [Action::Save]); assert_eq!(cmd(Z), [Action::Undo]); assert_eq!(cmd_shift(Z), [Action::Redo]); assert_eq!(cmd(O), [Action::Open]); }
#[test] fn transport_and_track_keys() { assert_eq!(press(Space), [Action::PlayStop]); assert_eq!(press(Enter), [Action::ToggleRecord]); assert_eq!(press(Num2), [Action::SelectTrack(Lead)]); assert_eq!(shift(Num4), [Action::ToggleMute(Drums)]); }
#[test] fn octave_keys_clamp() { for _ in 0..10 { press(Z); release(Z); } assert_eq!(live.octave(Chords), 0); for _ in 0..10 { press(X); release(X); } assert_eq!(live.octave(Chords), 7); }
#[test] fn lead_and_bass_default_octaves() { ctx.selected = Lead; assert_eq!(pitch_of(A), 72); ctx.selected = Bass; assert_eq!(pitch_of(A), 36); }
#[test] fn actions_fire_on_press_only() { press(Space); assert!(release(Space).is_empty()); }
```

- [ ] **Step 2: Run** `cargo test input` → fails.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `cargo test input` → passes.
- [ ] **Step 5: Commit** `feat: laptop keyboard input with held-key tracking`

---

### Task 11: Session, part 1: playing live

**Files:**
- Create: `src/session.rs`

**Interfaces:**
- Consumes: `LiveInput`, `Action`, `PlayCtx` (Task 10); `Project`, `History` (Task 2); `Recorder` (Task 4, constructed here and used in Task 13); `AudioCommand`, `AudioEvent`, `full_sync`, `diff_commands` (Task 9); `NORMAL_VELOCITY`
- Produces:
```rust
#[derive(Debug, PartialEq)] pub enum UiRequest { Save, Open }
pub struct Session {
    pub project: Project, pub history: History, pub recorder: Recorder, pub live: LiveInput,
    pub selected: TrackId, pub playing: bool, pub recording: bool,
    pub latency_ms: Option<f32>, pub status: Option<String>, pub file_path: Option<std::path::PathBuf>,
    sent: Project,   // what the audio thread was last told
}
impl Session {
    pub fn new(project: Project) -> Self;
    pub fn startup(&mut self, out: &mut Vec<AudioCommand>);   // full_sync, sent = project.clone()
    pub fn key(&mut self, key: Key, pressed: bool, repeat: bool, mods: Modifiers, at: Instant, playhead: f64,
               out: &mut Vec<AudioCommand>) -> Option<UiRequest>;
    pub fn release_all_keys(&mut self, out: &mut Vec<AudioCommand>);   // NoteOffs for held keys, then AllLiveNotesOff
    pub fn play_stop(&mut self, playhead: f64, out: &mut Vec<AudioCommand>);
    pub fn audio_event(&mut self, ev: AudioEvent);   // LatencySample → latency_ms; Garbage → dropped here (UI thread)
    pub fn sync(&mut self, out: &mut Vec<AudioCommand>);   // diff_commands(sent, project); then sent = project.clone()
}
```

Actions map to commands like this:
- NoteOn becomes `AudioCommand::NoteOn { velocity: NORMAL_VELOCITY, key_time: Some(at) }`.
- ToggleMute flips `params.muted`. The next `sync` sends it.
- SelectTrack sets `selected`.
- Save and Open come back as a `UiRequest`.

- [ ] **Step 1: Write the failing tests**

```rust
#[test] fn key_a_sends_note_on_with_timestamp() { assert_eq!(out, [AudioCommand::NoteOn { track: Chords, pitch: 60, velocity: 0.8, key_time: Some(at) }]); }
#[test] fn space_plays_and_stops() { /* Space */ assert_eq!(out, [AudioCommand::Play { count_in: false }]); assert!(s.playing); /* Space */ assert_eq!(out2, [AudioCommand::Stop]); assert!(!s.playing); }
#[test] fn number_keys_select_tracks() { /* Num3 then A */ assert_eq!(s.selected, Bass); assert!(matches!(out[..], [AudioCommand::NoteOn { track: Bass, pitch: 36, .. }])); }
#[test] fn shift_number_toggles_mute_and_syncs() { /* Shift+Num1, sync */ assert!(s.project.track(Chords).params.muted); assert!(matches!(out[..], [AudioCommand::SetTrackParams { track: Chords, .. }])); }
#[test] fn save_and_open_go_to_the_ui() { assert_eq!(s.key(S, true, false, CMD, at, 0.0, &mut out), Some(UiRequest::Save)); assert!(out.is_empty()); }
#[test] fn release_all_keys_stops_held_notes() { /* press A, S */ assert_eq!(out, [off(Chords, 60), off(Chords, 62), AudioCommand::AllLiveNotesOff]); }
#[test] fn latency_events_are_kept() { s.audio_event(AudioEvent::LatencySample { queue_ms: 1.5 }); assert_eq!(s.latency_ms, Some(1.5)); }
#[test] fn startup_sends_full_sync() { assert_eq!(out.len(), 17); }
#[test] fn sync_sends_nothing_when_unchanged() { s.startup(&mut vec![]); s.sync(&mut out); assert!(out.is_empty()); }
```

- [ ] **Step 2: Run** `cargo test session` → fails.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `cargo test session` → passes.
- [ ] **Step 5: Commit** `feat: session controller for live playing`

---

### Task 12: Audio device and the first playable window (milestone)

**Files:**
- Create: `src/audio/device.rs`, `src/ui/{mod.rs,app.rs}`
- Modify: `src/main.rs`

**Interfaces:**
- Consumes: `Engine`, `AudioCommand`, `AudioEvent`, capacities (Task 9); `Session`, `UiRequest` (Task 11)
- Produces:
```rust
// audio::device
#[derive(Clone, Copy, Debug)] pub struct DeviceInfo { pub sample_rate: u32, pub buffer_frames: Option<u32>, pub output_latency_ms: f32 }
pub struct AudioHandle { /* producer, pending VecDeque, consumer, playhead, latency atomic, info, cpal::Stream */ }
pub fn start_audio() -> anyhow::Result<AudioHandle>;
// default output device, f32 samples (otherwise an error); BufferSize::Fixed(128) when the device's range allows, else Default
impl AudioHandle {
    pub fn send_all(&mut self, cmds: &mut Vec<AudioCommand>);   // retry pending first; failed pushes go to pending, never dropped
    pub fn poll_events(&mut self, f: impl FnMut(AudioEvent));
    pub fn playhead(&self) -> f64;
    pub fn info(&self) -> DeviceInfo;   // output_latency_ms read from an AtomicU32 the callback updates from info.timestamp() (playback − callback)
}
// ui::app
pub struct GrooveboxApp { session: Session, audio: AudioHandle, cmds: Vec<AudioCommand>, pending_request: Option<UiRequest> }
impl GrooveboxApp { pub fn new(cc: &eframe::CreationContext<'_>, audio: AudioHandle) -> Self; }
impl eframe::App for GrooveboxApp {
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw_input: &mut egui::RawInput);
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame);
}
```

**`raw_input_hook`:**
- For each `Event::Key`, call `session.key(physical_key.unwrap_or(key), pressed, repeat, modifiers, Instant::now(), audio.playhead(), …)`.
- Remove every Key event whose key `map_key` knows from `raw_input.events`, so widgets never react to Space or Enter.
- On `Event::WindowFocused(false)`, or when `raw_input.focused` is false, call `session.release_all_keys`.
- Call `audio.send_all` right away.
- Store any `UiRequest` in `pending_request`. Task 17 handles it; until then it's ignored.

**`ui`:**
- Poll audio events into `session.audio_event`.
- Draw a top bar with:
  - a Play/Stop button and a playing indicator
  - four track buttons: the selected one highlighted, muted ones dimmed
  - `Latency ≈ {total} ms (key→audio {q}, buffer {b}, output {o})`, where the buffer figure is `buffer_frames / sample_rate`
- Then `session.sync` and `audio.send_all`.
- Call `ctx.request_repaint()` while playing.

**`main.rs`:** call `start_audio()`. On error, print it and exit with code 1. Then `eframe::run_native("Groovebox", …)` with an inner size of `[1200.0, 760.0]`.

- [ ] **Step 1: Implement device, app and main.**
- [ ] **Step 2: Build and test.** Run `cargo build --release && cargo test`. Both should succeed.
- [ ] **Step 3: Run the app.** `cargo run --release`, in the foreground. Close the window when finished.
- [ ] **Step 4: Alex checks it by ear** (Claude can't hear):
  - Space starts the starter beat.
  - A to ; play on tracks 1–3, and drums on track 4.
  - Hold A, press 2, release A: the note stops.
  - Hold a key and Cmd+Tab away: the note stops.
  - The latency readout shows under 20 ms total, and playing feels immediate.
- [ ] **Step 5: If needed, cut the latency.** If the total is over 15 ms or playing feels laggy, set the wgpu present mode in `NativeOptions::wgpu_options` to `wgpu::PresentMode::AutoNoVsync`, so frames stop waiting on vsync before reading input. Re-run and re-check, and record the before and after numbers in the commit message.
- [ ] **Step 6: Commit** `feat: playable window — live keys over the starter beat`

---

### Task 13: Recording, count-in, undo and clear

**Files:**
- Modify: `src/session.rs`, `src/ui/app.rs` (adds a Rec button, a metronome toggle and a quantize toggle to the top bar)

**Interfaces:**
- Consumes: `Recorder`, `RecordCtx`, `RawPlay` (Task 4); `History`, `Pattern::clear` (Task 2)
- Produces (added to `Session`):
```rust
pub fn toggle_record(&mut self, playhead: f64, out: &mut Vec<AudioCommand>);  // arm: begin_session + SetRecording(true); disarm: flush at playhead + SetRecording(false)
pub fn undo(&mut self);    // restore the previous NoteState, recorder.reset_checkpoint()
pub fn redo(&mut self);
pub fn clear_track(&mut self, track: TrackId);   // checkpoint, then clear
```

Changes:
- `play_stop`: starting sends `Play { count_in: self.recording }` and calls `recorder.begin_session()`. Stopping calls `recorder.flush(playhead, …)`, then sends `Stop`.
- `key`: ToggleRecord, Undo and Redo now call these methods.
- `audio_event(Played(raw))` calls `recorder.handle(raw, &RecordCtx::from_project(&project), …)`, but only while `recording` is true.

- [ ] **Step 1: Write the failing tests**

```rust
#[test] fn armed_play_starts_with_count_in() { s.toggle_record(0.0, &mut a); assert_eq!(a, [AudioCommand::SetRecording(true)]); s.play_stop(0.0, &mut b); assert_eq!(b, [AudioCommand::Play { count_in: true }]); }
#[test] fn unarmed_play_has_no_count_in() { s.play_stop(0.0, &mut b); assert_eq!(b, [AudioCommand::Play { count_in: false }]); }
#[test] fn recorded_notes_land_in_the_pattern_and_sync() {
    /* armed + playing; Played on Chords 60 @50.0, off @70.0 */
    assert_eq!(s.project.track(Chords).pattern.notes(), &[Note { start: 48, len: 24, pitch: 60, velocity: 0.8 }]);
    s.sync(&mut out); assert!(matches!(out[..], [AudioCommand::SetPattern { track: Chords, .. }]));
}
#[test] fn played_notes_are_ignored_when_not_recording() { assert!(s.project.track(Chords).pattern.notes().is_empty()); }
#[test] fn undo_removes_last_cycle_and_redo_restores() { /* default 2-bar loop (768): notes at 50 and 800 */ s.undo(); assert_eq!(chords_len(), 1); s.redo(); assert_eq!(chords_len(), 2); }
#[test] fn stopping_flushes_held_notes() { /* Played on @96, play_stop(150.0) */ assert_eq!(first_chords_note(), (96, 48)); }
#[test] fn disarming_flushes_held_notes() { /* Played on @96, toggle_record(150.0) */ assert_eq!(first_chords_note(), (96, 48)); }
#[test] fn clear_is_undoable() { s.clear_track(Drums); assert!(drums_empty()); s.undo(); assert_eq!(s.project.track(Drums).pattern, Project::default().track(Drums).pattern); }
#[test] fn cmd_z_undoes() { /* record a note, key(Z, CMD) */ assert!(chords_empty()); }
```

- [ ] **Step 2: Run** `cargo test session` → the new tests fail.
- [ ] **Step 3: Implement** the session changes, plus the Rec button (red while armed), the metronome checkbox (bound to `project.metronome`) and the quantize checkbox (bound to `project.quantize`) in the top bar.
- [ ] **Step 4: Run** `cargo test` → all pass.
- [ ] **Step 5: Alex checks it** with `cargo run --release`:
  - Enter then Space gives a 1-bar count-in.
  - Bass played over the beat records and loops.
  - A second pass layers on top.
  - Cmd+Z removes one loop's worth at a time.
- [ ] **Step 6: Commit** `feat: live recording with count-in, overdub, undo/redo, clear`

---

### Task 14: Knobs, track panel and transport controls

**Files:**
- Create: `src/ui/{knob.rs,transport.rs,tracks.rs}`
- Modify: `src/ui/app.rs`, `src/session.rs`

**Interfaces:**
- Consumes: `presets_for` (Task 6), `kits` (Task 7), `resize_loop` (Task 2), `DeviceInfo` (Task 12)
- Produces:
```rust
// knob
pub fn drag_value(value: f32, delta_y: f32, min: f32, max: f32) -> f32;   // dragging 200 px up covers the full range; clamped
pub fn knob(ui: &mut egui::Ui, value: &mut f32, min: f32, max: f32, default: f32, label: &str) -> egui::Response;  // vertical drag; double-click resets
// transport
pub fn transport_bar(ui: &mut egui::Ui, session: &mut Session, playhead: f64, info: &DeviceInfo, out: &mut Vec<AudioCommand>);
// tracks
pub fn track_panel(ui: &mut egui::Ui, session: &mut Session);
// session
pub fn set_loop_bars(&mut self, bars: LoopBars);   // checkpoint, then resize_loop on the note state
```

**Layout.** The transport bar runs along the top, the track panel down the left, and the grid in the centre (Tasks 15 and 16). That keeps the knobs, transport and grid visible together, as the spec requires.

**Transport bar,** left to right:
- Play/Stop, Rec, metronome, quantize.
- Tempo knob (60..=200, default 110, shows BPM) and swing knob (0..=1).
- Key combo (C, C#, … B) and scale combo (`Scale::ALL` names).
- Loop length as 1/2/4 buttons, using `set_loop_bars`.
- Delay-time combo, feedback knob (0..=0.9) and master knob.
- The latency text.

**Track panel:**
- Four track buttons, each with a mute toggle.
- For the selected track:
  - A preset combo: preset names for synth tracks, kit names for drums.
  - Knobs: Volume (0..=1), Filter (−1..=1, default 0), Reverb, Delay. Then Attack and Release on synth tracks, or Tune and Decay on drums, all defaulting to 0.5.
  - An octave readout on synth tracks.
  - A chord-mode checkbox on Chords only.
  - A Clear button.

There are no `TextEdit` or `DragValue` widgets anywhere.

- [ ] **Step 1: Write the failing tests**

```rust
#[test] fn drag_up_increases_and_clamps() {
    assert_eq!(drag_value(0.5, -50.0, 0.0, 1.0), 0.75); assert_eq!(drag_value(0.5, -100.0, 0.0, 1.0), 1.0);
    assert_eq!(drag_value(0.0, 40.0, -1.0, 1.0), -0.4); assert_eq!(drag_value(0.9, -500.0, 0.0, 1.0), 1.0);
}
#[test] fn loop_change_is_undoable() { s.set_loop_bars(LoopBars::Four); assert_eq!(kicks(), 16); s.undo(); assert_eq!((kicks(), s.project.loop_bars), (8, LoopBars::Two)); }
#[test] fn scale_change_keeps_recorded_notes() {
    /* Chords has a note at pitch 61; s.startup; s.project.scale = Scale::Major; s.sync */
    assert!(out.iter().all(|c| !matches!(c, AudioCommand::SetPattern { .. }))); assert_eq!(chords_notes()[0].pitch, 61);
}
```

- [ ] **Step 2: Run** `cargo test` → the new tests fail.
- [ ] **Step 3: Implement** the widgets, the panels, the layout and `set_loop_bars`.
- [ ] **Step 4: Run** `cargo test` → all pass.
- [ ] **Step 5: Alex checks it:**
  - The knobs feel right.
  - The filter sweeps low-pass to the left and high-pass to the right.
  - Presets and kits switch while playing.
  - Mute works.
  - Space never presses a focused button.
- [ ] **Step 6: Commit** `feat: knobs, track panel, transport controls`

---

### Task 15: Drum grid

**Files:**
- Create: `src/ui/{grid_geom.rs,drum_grid.rs}`
- Modify: `src/ui/app.rs`, `src/session.rs`

**Interfaces:**
- Consumes: `cycle_drum_step` (Task 2), `DRUM_KINDS` (Task 7), `TICKS_PER_STEP` (Task 1)
- Produces:
```rust
// grid_geom
#[derive(Clone, Copy, Debug)] pub struct GridGeom { pub rect: egui::Rect, pub cols: u32, pub rows: u32 }
impl GridGeom {
    pub fn cell_at(&self, pos: egui::Pos2) -> Option<(u32, u32)>;   // (col, row); None outside
    pub fn cell_rect(&self, col: u32, row: u32) -> egui::Rect;
    pub fn x_for_tick(&self, tick: f64) -> f32;                       // one column per TICKS_PER_STEP
}
// drum_grid
pub fn drum_grid(ui: &mut egui::Ui, pattern: &Pattern, loop_ticks: u32, playhead: Option<f64>) -> Option<(u32, u8)>;  // clicked (step, drum)
// session
pub fn drum_cell_clicked(&mut self, step: u32, drum: u8);   // checkpoint, then cycle_drum_step
```

The grid shows when Drums is selected:
- 8 rows labelled with the `DrumKind` names, Kick at the top.
- One column per step for the whole loop (16, 32 or 64), with every 4th column shaded as a beat and lines between bars.
- Cells drawn in three shades for off, on and accent.
- While playing, a playhead line at the playhead position modulo the loop length.

- [ ] **Step 1: Write the failing tests**

```rust
#[test] fn cell_at_maps_corners() {
    let g = GridGeom { rect: egui::Rect::from_min_max((0.0, 0.0).into(), (160.0, 80.0).into()), cols: 16, rows: 8 };
    assert_eq!(g.cell_at((0.5, 0.5).into()), Some((0, 0))); assert_eq!(g.cell_at((159.5, 79.5).into()), Some((15, 7)));
    assert_eq!(g.cell_at((160.5, 10.0).into()), None); assert_eq!(g.cell_at((-1.0, 10.0).into()), None);
}
#[test] fn x_for_tick_uses_steps() { assert_eq!(g.x_for_tick(0.0), 0.0); assert_eq!(g.x_for_tick(24.0), 10.0); }
#[test] fn drum_click_is_undoable() { s.project.track_mut(Drums).pattern.clear(); s.drum_cell_clicked(1, 0); assert_eq!(drum_notes(), [Note { start: 24, len: 24, pitch: 0, velocity: 0.8 }]); s.undo(); assert!(drum_notes().is_empty()); }
```

- [ ] **Step 2: Run** `cargo test` → the new tests fail.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `cargo test` → all pass.
- [ ] **Step 5: Alex checks it:** clicking cycles off → on → accent → off, live-recorded drum hits appear, and the playhead moves.
- [ ] **Step 6: Commit** `feat: drum grid`

---

### Task 16: Note grid

**Files:**
- Create: `src/ui/note_grid.rs`
- Modify: `src/ui/app.rs`, `src/session.rs`

**Interfaces:**
- Consumes: `GridGeom` (Task 15); `Pattern::{find, insert, remove_at, move_note, set_len}` (Task 2); `in_scale` (Task 1); `note_pitch` (Task 10)
- Produces:
```rust
#[derive(Clone, Copy, Debug, PartialEq)] pub enum NoteHit { Body(usize), RightEdge(usize), Empty { step: u32, pitch: u8 } }
pub fn hit_test(geom: &GridGeom, top_pitch: u8, notes: &[Note], pos: egui::Pos2) -> Option<NoteHit>;
// row 0 = top_pitch, pitch falls by one per row; RightEdge = the last 6 px of a note
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum NoteEdit { Add { start: u32, pitch: u8 }, Delete { start: u32, pitch: u8 }, BeginDrag,
                    Move { from: (u32, u8), to: (u32, u8) }, Resize { at: (u32, u8), len: u32 } }
pub fn note_grid(ui: &mut egui::Ui, pattern: &Pattern, loop_ticks: u32, root: u8, scale: Scale,
                 octave: i8, playhead: Option<f64>) -> Vec<NoteEdit>;
// session
pub fn apply_note_edit(&mut self, track: TrackId, edit: NoteEdit);
// Add, Delete and BeginDrag take a checkpoint; Move and Resize don't, so one gesture = one undo step.
// Notes are identified by (start, pitch), which Pattern::insert keeps unique.
```

**Rows:** 36 pitches, three octaves, from `12·octave` (one octave below the track's playing C) up to `12·octave + 35`.

**Interactions:**
- Click an empty cell to add a one-step note at `NORMAL_VELOCITY`.
- Right-click or Cmd-click a note to delete it.
- Drag a note's body to move it, snapped to steps and rows: `BeginDrag`, then one `Move` per cell change.
- Drag a note's right edge to change its length: `BeginDrag`, then `Resize`, in whole steps, at least one step.

The grid remembers the dragged note's current `(start, pitch)` in egui temp memory.

**Drawing:**
- In-scale rows lighter when a scale is set, and root rows marked.
- Black-key rows darker.
- Notes outside the current scale drawn in a warning colour (spec).
- A playhead line.

- [ ] **Step 1: Write the failing tests**

```rust
#[test] fn hit_test_finds_body_edge_and_empty() {
    let g = GridGeom { rect: egui::Rect::from_min_max((0.0, 0.0).into(), (320.0, 360.0).into()), cols: 32, rows: 36 };  // 10×10 cells
    let notes = [Note { start: 48, len: 48, pitch: 83, velocity: 0.8 }];                                            // row 0, x 20..40
    assert_eq!(hit_test(&g, 83, &notes, (25.0, 5.0).into()), Some(NoteHit::Body(0)));
    assert_eq!(hit_test(&g, 83, &notes, (37.0, 5.0).into()), Some(NoteHit::RightEdge(0)));
    assert_eq!(hit_test(&g, 83, &notes, (5.0, 15.0).into()), Some(NoteHit::Empty { step: 0, pitch: 82 }));
}
#[test] fn a_drag_is_one_undo_step() {
    /* Chords note at (0, 60); undo_len = u */
    s.apply_note_edit(Chords, NoteEdit::BeginDrag);
    s.apply_note_edit(Chords, NoteEdit::Move { from: (0, 60), to: (24, 60) });
    s.apply_note_edit(Chords, NoteEdit::Move { from: (24, 60), to: (48, 62) });
    assert_eq!(chords_keys(), [(48, 62)]); assert_eq!(s.history.undo_len(), u + 1); s.undo(); assert_eq!(chords_keys(), [(0, 60)]);
}
#[test] fn add_and_delete_are_undoable() { /* Add (24, 64) → 1 note; Delete (24, 64) → 0; undo → 1; undo → 0 */ }
#[test] fn resize_clamps_to_loop() { /* note at (720, 60), loop 768; Resize len 999 */ assert_eq!(chords_notes()[0].len, 48); }
```

- [ ] **Step 2: Run** `cargo test` → the new tests fail.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `cargo test` → all pass.
- [ ] **Step 5: Alex checks it:** fix a wrong recorded note by moving it, delete one, stretch one, and see out-of-scale notes highlighted after changing the scale.
- [ ] **Step 6: Commit** `feat: note grid for synth tracks`

---

### Task 17: Save and open

**Files:**
- Modify: `src/session.rs`, `src/ui/app.rs`, `src/ui/transport.rs` (Save and Open buttons)

**Interfaces:**
- Consumes: `file::{save, load, FILE_EXTENSION}` (Task 3), `full_sync` (Task 9), `UiRequest` (Task 11)
- Produces (added to `Session`):
```rust
pub fn prepare_for_dialog(&mut self, out: &mut Vec<AudioCommand>);   // release_all_keys (a modal dialog would swallow key releases)
pub fn load_project(&mut self, project: Project, path: PathBuf, out: &mut Vec<AudioCommand>);
// release held keys; Stop if playing; disarm; replace project; History::default(); recorder.begin_session(); full_sync; file_path = Some(path)
pub fn open_path(&mut self, path: &Path, out: &mut Vec<AudioCommand>);   // load → load_project, or status "Couldn't open <name>: <error>" with the project untouched
pub fn save_to(&mut self, path: &Path);                                  // save → status "Saved <name>" and file_path, or "Couldn't save: <error>"
```

**App:**
- **Save** (Cmd+S or the button): call `prepare_for_dialog`. Use `file_path` if set. Otherwise open an `rfd::FileDialog` save dialog with a "Groovebox" filter on `groove` and default name `untitled.groove`. If a path comes back, call `save_to`.
- **Open:** call `prepare_for_dialog`, open an `rfd::FileDialog` file picker with the same filter, and call `open_path` with the result.
- A cancelled dialog does nothing.
- The window title shows the file name.
- The status text appears in the transport bar.

- [ ] **Step 1: Write the failing tests**

```rust
#[test] fn dialog_releases_held_keys() { /* press A */ s.prepare_for_dialog(&mut out); assert_eq!(out, [off(Chords, 60), AudioCommand::AllLiveNotesOff]); }
#[test] fn load_replaces_project_and_clears_history() { /* one edit so undo_len = 1; load_project(other) */ assert_eq!(s.project, other); assert_eq!(s.history.undo_len(), 0); assert_eq!(set_pattern_count(&out), 4); }
#[test] fn load_while_playing_stops() { /* playing */ assert!(out.contains(&AudioCommand::Stop)); assert!(!s.playing && !s.recording); }
#[test] fn failed_open_keeps_current_project() {
    /* write "not json" to path */ let before = s.project.clone(); s.open_path(&path, &mut out);
    assert_eq!(s.project, before); assert!(s.status.as_deref().unwrap().starts_with("Couldn't open"));
}
#[test] fn save_then_open_round_trips() { s.project.tempo_bpm = 97.0; s.save_to(&path); let mut t = Session::new(Project::default()); t.open_path(&path, &mut out); assert_eq!(t.project.tempo_bpm, 97.0); }
```

- [ ] **Step 2: Run** `cargo test session` → the new tests fail.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `cargo test` → all pass.
- [ ] **Step 5: Alex checks it:** save a loop, quit, reopen the app, open the file, and the loop plays as before. Cancelling either dialog changes nothing.
- [ ] **Step 6: Commit** `feat: save and open projects`

---

### Task 18: Sound pass and the weekend test

**Files:**
- Modify: `src/audio/synth/presets.rs`, `src/audio/drums/kits.rs`, `src/project/model.rs` (default levels)

- [ ] **Step 1: Render.** Run `cargo run --release --example render_presets`. It should list 16 WAVs in `target/renders/`.
- [ ] **Step 2: Alex listens** to each file (Claude can't hear) and notes, per preset or kit: keep, or what's wrong (harsh, quiet, too long, muddy and so on).
- [ ] **Step 3: Adjust** the preset and kit parameters and the default mix levels from those notes. Keep every name.
- [ ] **Step 4: Test.** Run `cargo test`. Everything should pass; the bounded-output and audibility tests guard the retuning.
- [ ] **Step 5: Repeat** Steps 1–4 until Alex is happy with the sounds.
- [ ] **Step 6: The weekend test.** This is the spec's success criterion: from launch, Alex builds a 4-bar loop with drums, bass, chords and lead in 10 to 15 minutes. Note what got in the way. A bug becomes a fix with a test. A wish goes on a "later" list under the spec's non-goals.
- [ ] **Step 7: Commit** `sound: tune presets and kits by ear`
