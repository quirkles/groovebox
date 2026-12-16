# More and Better Sounds — Round 1 Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Make the groovebox's sounds wide and varied. This round covers stereo tracks with Pan, a better analog engine, 4-operator FM, three engine knobs with Shape modulation, one shared library of 30 sounds grouped by kind, and four new drum kits.

**Architecture:** Every track's signal becomes stereo, from the voice to the mix, with a pair of inserts and track filters per track and a Pan stage. Sounds move from per-track lists into one `library()` grouped by `Kind`, and projects save each synth track's sound by name. `SynthPreset` splits into fields every engine shares plus an `Engine` enum: `Analog` gains unison, pulse, filter types, drive and pitch drop, and `Fm` becomes 4-operator. Three engine knobs per track (`TrackParams.engine`) are labelled by the sound's engine. One of them, Shape, is also an Env and LFO target.

**Tech Stack:** Rust 2024, eframe/egui 0.38, cpal, fundsp 0.23, rtrb, serde/serde_json.

**Spec:** `docs/superpowers/specs/2026-12-16-more-sounds-design.md` (Round 1 only; Plaits is Round 2 and a separate plan).

## Global Constraints

- "Everything stays synthesized; no sample files."
- "`Engine::render` and everything it calls never allocates, frees or locks."
- "Saved files: stay JSON with serde defaults; new fields default to 'as the sound is designed'."
- Old projects open and use the sound they used. The 13 existing sounds keep their names: Warm Pad, E-Piano, Pluck, Organ, Strings, Saw Lead, Square Lead, Soft Sine, Acid Lead, Sub Bass, Acid Bass, Pluck Bass, FM Bass.
- "Choosing a sound changes only the sound": every knob keeps its position and stays relative to the new sound. Volume, pan, insert, sends and mute/solo stay put.
- Chords stays poly; Lead and Bass stay mono, whatever sound they load.
- Every knob at centre leaves the sound as designed. Every knob shown changes the sound.
- Knob rows hold at most four knobs (existing test `rows_hold_at_most_four_knobs`). Hover hints are plain words, one line.
- Library kinds, in this order: Bass, Keys, Organ, Pad, Lead, Pluck & Bell, Stab, FX. Track defaults: Chords "Warm Pad", Lead "Saw Lead", Bass "Sub Bass".
- Never launch the GUI normally. Check the UI with the no-focus snapshot hook: `GROOVEBOX_SNAPSHOT=/abs/out.bmp GROOVEBOX_SNAPSHOT_TRACK=1..4 GROOVEBOX_SNAPSHOT_PAGE=sound|env|lfo|insert|sends target/release/groovebox`, then `sips -s format png`.
- Work in `/Users/alexanderquirk/code/groovebox`; `cd` there first in every shell call.
- Every commit message ends with `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`.
- Process cap: at most 4 processes at once, counting subagents, background commands and wait loops. Wait loops sleep and time out.
- Each task ends green: `cargo test --lib` passes and `cargo build --release --all-targets` has no warnings.

## Review Focus

1. **Projects saved before this change** use per-track preset numbers and have no `sound`, `pan`, `engine`, `env_shape` or `lfo_shape` fields. They must open on the same sound names, with centred pan, centred engine knobs and no Shape modulation. Tests: `old_per_track_numbers_load_as_the_same_sound` (Task 2), `old_files_load_with_centred_pan` (Task 1), `old_files_have_centred_engine_knobs_and_no_shape_modulation` (Task 5).
2. **Big loudness jumps** when switching between the 30 sounds or the 7 kits. Tests: `every_sound_is_about_as_loud` (Task 6), `every_kit_is_finite_bounded_and_about_as_loud` (Task 7).
3. **Switching sound while a chord is held,** for example from a 7-copy unison pad to a 1-copy bass, must stay finite and bounded: no NaN, no blow-up. Test: `switching_sound_mid_chord_stays_finite_and_bounded` (Task 3).
4. **Extreme settings:** engine knobs at 0 or 1, Env → Shape at ±1, and LFO → Shape at full with a fast LFO must stay finite and audible on every sound. That rules out a pulse width of 0 or 1 going silent or turning into DC. Test: `extreme_knobs_and_full_modulation_stay_finite_and_audible` (Task 5).
5. **CPU in the worst case:** all three synth tracks holding chords on the heaviest unison sounds, plus drums and effects. Test: `renders_faster_than_real_time`, extended in Task 6 and run with `--release`.

---

### Task 1: Stereo signal path and Pan

**Files:**
- Modify: `src/audio/synth/voice.rs` (render returns `(f32, f32)`, still the same value on both sides)
- Modify: `src/audio/synth/track.rs` (`render` returns `(f32, f32)`; test helper `render` returns the mid `0.5 * (l + r)`; add helper `render_stereo`; `pinned_render` uses the mid)
- Modify: `src/audio/engine.rs` (insert and track-filter pairs, pan, stereo sends)
- Modify: `src/audio/drums/track.rs` only if needed (drums stay mono; the engine pans them)
- Modify: `src/audio/params.rs` (add `pan_gains`)
- Modify: `src/project/model.rs` (`TrackParams.pan`), `src/project/file.rs` (sanitize, tests)
- Modify: `src/ui/pages.rs` (Pan first on the Sends page)

**Interfaces:**
- Produces:
  - `SynthTrack::render(&mut self) -> (f32, f32)`
  - `pub fn pan_gains(pan: f32) -> (f32, f32)` in `src/audio/params.rs`
  - `TrackParams.pan: f32`, range −1..=1, default 0.0
  - In the engine: `inserts: [[Insert; 2]; 4]` and `filters: [[TrackFilter; 2]; 4]` (left, right)

- [ ] **Step 1: Write the failing tests**

In `src/audio/params.rs` tests:
```rust
#[test]
fn pan_gains_keep_the_centre_unchanged() {
    assert_eq!(pan_gains(0.0), (1.0, 1.0));
    assert_eq!(pan_gains(-1.0).1, 0.0);
    assert_eq!(pan_gains(1.0).0, 0.0);
    let (l, r) = pan_gains(0.5);
    assert!(l < 1.0 && r == 1.0);
}
```
In `src/audio/engine.rs` tests:
```rust
#[test]
fn pan_hard_left_silences_the_right_side() {
    let s = hold(Lead, 60, TrackParams { pan: -1.0, ..TrackParams::default() }, 0.3);
    assert!(s.chunks(2).all(|f| f[1].abs() < 1e-6));
    assert!(s.chunks(2).any(|f| f[0].abs() > 0.01));
}

#[test]
fn drums_follow_pan() {
    let s = hold(Drums, 0, TrackParams { pan: 1.0, ..TrackParams::default() }, 0.3);
    assert!(s.chunks(2).all(|f| f[0].abs() < 1e-6));
}

#[test]
fn a_stereo_insert_keeps_a_centred_mono_track_centred() {
    let s = hold(Lead, 60, with_insert(InsertType::Phaser, [0.6, 0.8, 0.5]), 0.3);
    assert!(s.chunks(2).all(|f| f[0] == f[1]));
}
```
In `src/project/file.rs` tests:
```rust
#[test]
fn old_files_load_with_centred_pan() {
    let mut v = serde_json::to_value(Project::default()).unwrap();
    for t in 0..4 {
        v["tracks"][t]["params"].as_object_mut().unwrap().remove("pan");
    }
    let (_dir, path) = temp();
    std::fs::write(&path, v.to_string()).unwrap();
    assert!(load(&path).unwrap().tracks.iter().all(|t| t.params.pan == 0.0));
}
```
In `src/ui/pages.rs` tests: add `"Pan"` to the bipolar list in `defaults_sit_inside_knob_ranges`, and:
```rust
#[test]
fn sends_page_starts_with_pan() {
    let first = &knob_rows(Page::Sends, TrackId::Lead)[0][0];
    assert_eq!((first.label, first.min, first.max), ("Pan", -1.0, 1.0));
}
```

- [ ] **Step 2: Run the tests and confirm they fail**

Run: `cd /Users/alexanderquirk/code/groovebox && cargo test --lib 2>&1 | tail -20`
Expected: compile errors (no `pan`, no `pan_gains`) or the new tests FAIL. Add `todo!()` stubs if needed so that the only failures are the new tests.

- [ ] **Step 3: Implement**

- **`pan_gains`:** a balance law. Centre is (1, 1); moving right lowers only the left gain, reaching 0 at +1, and moving left mirrors that. The curve between is the builder's choice.
- **Voice and track:** return `(x, x)`.
- **`mix_frame`:**
  - Per track: the left and right inserts, then the left and right track filters, then pan, then volume.
  - Sends: dry, delay and reverb take the two sides separately. The chorus send takes the mid, `0.5 * (l + r)`.
  - Drums: the mono drum output feeds both sides before the insert.
  - `SetTrackParams` sets both inserts of the pair.
- **TrackParams:** add `pan`, sanitize it to −1..=1, and put the `Pan` knob first on the Sends row (bipolar, hint: "Where the track sits: left, centre or right.").

- [ ] **Step 4: Run all tests**

Run: `cd /Users/alexanderquirk/code/groovebox && cargo test --lib 2>&1 | grep -E 'test result|FAILED|panicked'`
Expected: all pass. `presets_sound_as_before` passes with `EXPECTED` unchanged: a mono voice's mid is bit-identical to the old mono output.

- [ ] **Step 5: Build and take a snapshot**

Run: `cd /Users/alexanderquirk/code/groovebox && cargo build --release --all-targets 2>&1 | grep -c '^warning'`
Expected: `0`.

Then take a snapshot of track 2 on page `sends`. Expected: four knobs (Pan, Chorus, Delay, Reverb) fit in one row.

- [ ] **Step 6: Commit**

```bash
git add -A src && git commit -m "feat: stereo tracks and a Pan knob" -m "Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---

### Task 2: One shared sound library, saved by name

**Files:**
- Modify: `src/audio/synth/presets.rs` (add `Kind`, `library()`, `library_by_kind()`, `index_of()`; remove `presets_for`)
- Modify: `src/audio/synth/mod.rs`, `src/audio/synth/track.rs` (`new` picks the track default; `set_preset` indexes `library()`; add `set_sound`)
- Modify: `src/project/model.rs` (`TrackState.sound`, `DEFAULT_SOUNDS`, `KIT_COUNT` replaces `PRESET_COUNTS`)
- Modify: `src/project/file.rs` (legacy name tables, migration in `sanitize`)
- Modify: `src/audio/sync.rs` (name to index)
- Modify: `src/ui/tracks.rs` (picker grouped by kind)
- Modify: `examples/render_presets.rs` (iterate `library()`; look sounds up with `index_of`)
- Modify: `src/audio/drums/kits.rs` test (`KIT_COUNT`)

**Interfaces:**
- Produces:
  - `#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)] pub enum Kind { Bass, Keys, Organ, Pad, Lead, PluckBell, Stab, Fx }`, with `Kind::ALL` and `Kind::name()`: "Bass", "Keys", "Organ", "Pad", "Lead", "Pluck & Bell", "Stab", "FX".
  - `SynthPreset.kind: Kind`
  - `pub fn library() -> &'static [SynthPreset]` (sorted by kind)
  - `pub fn library_by_kind() -> Vec<(Kind, Vec<usize>)>` (kinds with no sounds are left out)
  - `pub fn index_of(track: TrackId, name: &str) -> usize` (an unknown name gives the track's default; Drums gives 0)
  - `pub const DEFAULT_SOUNDS: [&str; 3] = ["Warm Pad", "Saw Lead", "Sub Bass"]` in `src/project/model.rs`, indexed by synth track
  - `TrackState.sound: String`: the synth track's sound name; empty on Drums
  - `TrackState.preset`: now only the drum kit index
  - `pub const KIT_COUNT: usize = 3` in `src/project/model.rs` (Task 7 sets it to 7)
  - `SynthTrack::set_sound(&mut self, sound: SynthPreset)`: same knob-keeping behaviour as `set_preset`
  - `AudioCommand::SetPreset` is unchanged: a `library()` index for synth tracks, a kit index for Drums.

- [ ] **Step 1: Write the failing tests**

In `src/audio/synth/presets.rs` tests (replacing `preset_names`):
```rust
#[test]
fn library_lists_the_original_sounds_by_kind() {
    let names: Vec<_> = library().iter().map(|p| p.name).collect();
    assert_eq!(names, ["Sub Bass", "Acid Bass", "Pluck Bass", "FM Bass", "E-Piano", "Organ", "Warm Pad", "Strings",
                       "Saw Lead", "Square Lead", "Soft Sine", "Acid Lead", "Pluck"]);
}

#[test]
fn library_is_in_kind_order_with_unique_names() {
    assert!(library().windows(2).all(|w| w[0].kind <= w[1].kind));
    let mut names: Vec<_> = library().iter().map(|p| p.name).collect();
    names.sort();
    names.dedup();
    assert_eq!(names.len(), library().len());
}

#[test]
fn kinds_with_no_sounds_are_left_out() {
    let kinds: Vec<_> = library_by_kind().into_iter().map(|(k, _)| k).collect();
    assert_eq!(kinds, [Kind::Bass, Kind::Keys, Kind::Organ, Kind::Pad, Kind::Lead, Kind::PluckBell]);
}

#[test]
fn unknown_names_fall_back_to_the_track_default() {
    let name = |t, n| library()[index_of(t, n)].name;
    assert_eq!(name(TrackId::Lead, "Acid Lead"), "Acid Lead");
    assert_eq!(name(TrackId::Lead, "No Such Sound"), "Saw Lead");
    assert_eq!(name(TrackId::Bass, ""), "Sub Bass");
    assert_eq!(name(TrackId::Chords, "Nope"), "Warm Pad");
}
```
In `src/project/file.rs` tests:
```rust
#[test]
fn old_per_track_numbers_load_as_the_same_sound() {
    let mut v = serde_json::to_value(Project::default()).unwrap();
    for (t, n) in [(0, 1), (1, 3), (2, 3)] {
        v["tracks"][t]["preset"] = n.into();
        v["tracks"][t].as_object_mut().unwrap().remove("sound");
    }
    let (_dir, path) = temp();
    std::fs::write(&path, v.to_string()).unwrap();
    let p = load(&path).unwrap();
    let sounds: Vec<_> = p.tracks[..3].iter().map(|t| t.sound.as_str()).collect();
    assert_eq!(sounds, ["E-Piano", "Acid Lead", "FM Bass"]);
}

#[test]
fn sound_names_round_trip() {
    let mut p = Project::default();
    p.track_mut(TrackId::Lead).sound = "Warm Pad".into();
    let (_dir, path) = temp();
    save(&p, &path).unwrap();
    assert_eq!(load(&path).unwrap().track(TrackId::Lead).sound, "Warm Pad");
}
```
Update the existing tests:
- `out_of_range_values_are_sanitized`: also remove `tracks[0].sound`; with `preset` 42, expect `p.tracks[0].sound == "Warm Pad"`. Then set `tracks[3].preset = 9` and expect the drum kit to be `0`.
- `missing_nested_fields_fall_back_to_defaults`: remove both `preset` and `sound` from track 2 and expect `"Sub Bass"`.

In `src/audio/sync.rs` tests, change `param_and_preset_changes` to set `q.track_mut(TrackId::Lead).sound = "Acid Lead".into()` and expect `SetPreset { track: TrackId::Lead, preset: index_of(TrackId::Lead, "Acid Lead") }`. Add to `full_sync_covers_everything`:
```rust
assert!(out.contains(&AudioCommand::SetPreset { track: TrackId::Chords, preset: index_of(TrackId::Chords, "Warm Pad") }));
```
In `src/audio/synth/track.rs` tests:
```rust
#[test]
fn any_track_can_load_any_sound_and_keeps_its_voicing() {
    let mut tr = SynthTrack::new(Lead, SR);
    tr.set_preset(index_of(Lead, "Warm Pad"));
    tr.note_on(60, 0.8);
    tr.note_on(64, 0.8);
    assert_eq!(tr.active_voices(), 1);
    assert!(peak(&render(&mut tr, 0.5)) > 0.01);
}
```
Point `presets_sound_as_before`, `preset()` and the other `presets_for` users in the track tests at `library()` and `index_of`. `EXPECTED` stays unchanged.

- [ ] **Step 2: Run the tests and confirm they fail**

Run: `cd /Users/alexanderquirk/code/groovebox && cargo test --lib 2>&1 | tail -20`
Expected: compile errors or the new tests FAIL. Stub with `todo!()` until only the new tests fail.

- [ ] **Step 3: Implement**

- **Library:** one `const LIBRARY` in kind order, holding the 13 existing sounds with their kinds:
  - Bass: Sub Bass, Acid Bass, Pluck Bass, FM Bass
  - Keys: E-Piano
  - Organ: Organ
  - Pad: Warm Pad, Strings
  - Lead: Saw Lead, Square Lead, Soft Sine, Acid Lead
  - Pluck & Bell: Pluck
- **`Project::default`:** sets `sound` from `DEFAULT_SOUNDS`.
- **`sanitize`, per synth track:** if `sound` is empty, take the name from a legacy table in `file.rs` (`["Warm Pad","E-Piano","Pluck","Organ","Strings"]`, `["Saw Lead","Square Lead","Soft Sine","Acid Lead"]`, `["Sub Bass","Acid Bass","Pluck Bass","FM Bass"]`). Use `preset` as the index; out of range gives entry 0. Then set the synth track's `preset` to 0.
- **`sanitize`, drums:** clamp `preset` to `KIT_COUNT`.
- **`sync.rs`:** compares `sound` for synth tracks and `preset` for Drums, and sends `index_of`.
- **Picker:** a `ComboBox` listing each kind from `library_by_kind()` as a weak, non-selectable heading, followed by its sounds. Clicking a sound sets `track.sound = name.to_owned()`. The selected text is `library()[index_of(track, &sound)].name`.

- [ ] **Step 4: Run all tests**

Run: `cd /Users/alexanderquirk/code/groovebox && cargo test --lib 2>&1 | grep -E 'test result|FAILED|panicked'`
Expected: all pass, and `presets_sound_as_before` is unchanged.

- [ ] **Step 5: Build, render and commit**

Run: `cd /Users/alexanderquirk/code/groovebox && cargo build --release --all-targets 2>&1 | grep -c '^warning'`. Expected: `0`.
Run: `cargo run --release --example render_presets 2>&1 | tail -3`. Expected: it finishes and writes WAVs to `target/renders/`.
```bash
git add -A src examples && git commit -m "feat: one shared sound library, saved by name" -m "Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---

### Task 3: Analog engine — unison, pulse, filter types, drive, pitch drop

**Files:**
- Modify: `src/audio/synth/presets.rs` (split into shared fields plus `Engine`; add `BASE`, `BASE_ANALOG`)
- Create: `src/audio/synth/analog.rs` (unison oscillator bank)
- Create: `src/audio/dsp/drive.rs`
- Modify: `src/audio/dsp/osc.rs` (`Wave::Pulse`, `next_with_width`, `set_phase`)
- Modify: `src/audio/dsp/filter.rs` (`FilterType`, `VoiceFilter`)
- Modify: `src/audio/dsp/mod.rs`, `src/audio/synth/mod.rs`, `src/audio/synth/voice.rs`, `src/audio/synth/track.rs`

**Interfaces:**
- Consumes: `library()`, `index_of`, `set_sound` (Task 2); stereo `render` (Task 1).
- Produces:
```rust
// presets.rs
pub struct SynthPreset {
    pub name: &'static str, pub kind: Kind, pub engine: Engine,
    pub filter_type: FilterType, pub cutoff_hz: f32, pub resonance: f32,
    pub filter_env_hz: f32, pub filter_env: AdsrParams, pub amp_env: AdsrParams,
    /// 0 = clean.
    pub drive: f32,
    pub pitch_drop: PitchDrop,
    pub glide: f32, pub gain: f32,
}
pub enum Engine { Analog(Analog), Fm(Fm) }   // Fm keeps its 2-operator fields until Task 4
pub struct Analog {
    pub osc1: Wave, pub osc2: Wave, pub osc2_semitones: f32, pub osc2_detune_cents: f32,
    pub osc_mix: f32, pub sub_level: f32, pub noise_level: f32,
    /// 0.05..=0.95, used by Wave::Pulse.
    pub pulse_width: f32,
    /// 1..=7 copies of the oscillator pair per note.
    pub unison: u8,
    /// Cents between the lowest and highest copy.
    pub unison_detune_cents: f32,
    /// 0..=1: 0 puts every copy in the centre.
    pub width: f32,
}
/// A note starts `semitones` above its pitch and falls to it over `time` seconds.
pub struct PitchDrop { pub semitones: f32, pub time: f32 }
pub(crate) const BASE: SynthPreset;          // what every sound starts from: Analog, LP12, no drive, no drop
pub(crate) const BASE_ANALOG: Analog;        // unison 1, width 0, pulse_width 0.5
// dsp/osc.rs
pub enum Wave { Sine, Triangle, Saw, Square, Pulse }
impl Osc {
    pub fn next_with_width(&mut self, wave: Wave, freq: f32, pulse_width: f32, sample_rate: f32) -> f32;
    pub fn set_phase(&mut self, phase: f32);
}
// dsp/filter.rs
#[derive(Clone, Copy, Debug, PartialEq, Eq)] pub enum FilterType { Lp12, Lp24, Bp, Hp }
#[derive(Clone, Copy, Default)] pub struct VoiceFilter { /* two Svf stages */ }
impl VoiceFilter { pub fn process(&mut self, x: f32, ty: FilterType, cutoff_hz: f32, q: f32, sample_rate: f32) -> f32; }
// dsp/drive.rs
/// Saturation inside a voice. `amount` 0 returns `x` unchanged; up to 1 is heavy.
pub fn drive(x: f32, amount: f32) -> f32;
```

- [ ] **Step 1: Re-point the regression test, then write the failing tests**

First, in `src/audio/synth/track.rs` tests, move the 13 original sound definitions into a test-only `const ORIGINAL_SOUNDS: [(TrackId, SynthPreset); 13]`, giving each the track `presets_sound_as_before` rendered it on. Express them in the new struct as this task changes it: `Analog { unison: 1, width: 0.0, .. }`, `FilterType::Lp12`, `drive: 0.0`, no pitch drop. Make `presets_sound_as_before` and `pinned_render` render these through `set_sound`. `EXPECTED` must not change, so later retuning of `library()` entries can't break this engine check.

Then add:
```rust
// src/audio/dsp/osc.rs
#[test]
fn pulse_width_sets_the_share_of_the_cycle_spent_high() {
    let mut osc = Osc::default();
    let s: Vec<f32> = (0..48_000).map(|_| osc.next_with_width(Wave::Pulse, 100.0, 0.25, 48_000.0)).collect();
    let high = s.iter().filter(|x| **x > 0.0).count() as f32 / s.len() as f32;
    assert!((high - 0.25).abs() < 0.02, "{high}");
}

// src/audio/dsp/filter.rs  (sine through each type, RMS out over in)
#[test]
fn filter_types_shape_the_spectrum() {
    // cutoff 500 Hz, Q 0.7
    assert!(gain(FilterType::Lp24, 2_000.0) < 0.5 * gain(FilterType::Lp12, 2_000.0));
    assert!(gain(FilterType::Hp, 100.0) < 0.2 && gain(FilterType::Hp, 4_000.0) > 0.8);
    assert!(gain(FilterType::Bp, 500.0) > 4.0 * gain(FilterType::Bp, 4_000.0));
    assert!((gain(FilterType::Lp12, 50.0) - 1.0).abs() < 0.05);
}

// src/audio/dsp/drive.rs
#[test]
fn no_drive_is_clean_and_more_drive_is_brighter_but_bounded() {
    for x in [-1.0, -0.3, 0.0, 0.2, 0.9] { assert_eq!(drive(x, 0.0), x); }
    let sine: Vec<f32> = (0..4_800).map(|i| (i as f32 * 0.05).sin()).collect();
    let driven: Vec<f32> = sine.iter().map(|x| drive(*x, 1.0)).collect();
    assert!(driven.iter().all(|y| y.abs() <= 1.5));
    assert!(brightness(&driven) > brightness(&sine));
}

// src/audio/synth/track.rs
fn analog(a: Analog) -> SynthPreset { SynthPreset { engine: Engine::Analog(a), ..BASE } }

#[test]
fn unison_spreads_copies_across_left_and_right() {
    let wide = analog(Analog { unison: 5, unison_detune_cents: 20.0, width: 1.0, ..BASE_ANALOG });
    let narrow = analog(Analog { width: 0.0, ..match wide.engine { Engine::Analog(a) => a, _ => unreachable!() } });
    let (l, r) = held_stereo(wide, &[60], 0.5);
    assert!(differ(&l, &r) > 0.05 * rms(&l));
    let (l, r) = held_stereo(narrow, &[60], 0.5);
    assert_eq!(l, r);
}

#[test]
fn unison_keeps_about_the_same_loudness() {
    let one = held_mid(analog(BASE_ANALOG), &[60], 0.5);
    let seven = held_mid(analog(Analog { unison: 7, unison_detune_cents: 25.0, ..BASE_ANALOG }), &[60], 0.5);
    let db = 20.0 * (rms(&seven) / rms(&one)).log10();
    assert!(db.abs() < 3.0, "{db} dB");
}

#[test]
fn pitch_drop_starts_high_and_lands_on_the_note() {
    let s = SynthPreset { pitch_drop: PitchDrop { semitones: 12.0, time: 0.1 },
                          ..analog(Analog { osc1: Wave::Sine, osc_mix: 0.0, ..BASE_ANALOG }) };
    let mid = held_mid(s, &[57], 0.5); // A3 = 220 Hz
    let hz = |a: f32, b: f32| zero_crossings(&mid[(a * SR) as usize..(b * SR) as usize]) as f32 / 2.0 / (b - a);
    assert!(hz(0.0, 0.01) > 1.5 * hz(0.3, 0.4));
    assert!((hz(0.3, 0.4) - 220.0).abs() < 7.0);
}

#[test]
fn switching_sound_mid_chord_stays_finite_and_bounded() {
    let mut tr = SynthTrack::new(Chords, SR);
    tr.set_sound(analog(Analog { unison: 7, unison_detune_cents: 30.0, width: 1.0, ..BASE_ANALOG }));
    for i in 0..8 { tr.note_on(48 + 3 * i, 1.0); }
    render_stereo(&mut tr, 0.2);
    tr.set_preset(index_of(Bass, "Sub Bass"));
    let s = render_stereo(&mut tr, 0.5);
    assert!(s.iter().all(|(l, r)| l.is_finite() && r.is_finite() && l.abs() <= 1.5 && r.abs() <= 1.5));
}
```
(`held_stereo(sound, pitches, secs) -> (Vec<f32>, Vec<f32>)`, `held_mid(sound, pitches, secs) -> Vec<f32>` and `differ` are new test helpers. They play the pitches on a Chords track with default params.)

- [ ] **Step 2: Run the tests and confirm they fail**

Run: `cd /Users/alexanderquirk/code/groovebox && cargo test --lib 2>&1 | tail -20`
Expected: the new tests FAIL or don't compile until stubbed. `presets_sound_as_before` still passes.

- [ ] **Step 3: Implement**

- **Oscillators:** `Wave::Pulse` uses PolyBLEP like Square, at `pulse_width` clamped to 0.05..=0.95. `next(wave, freq, sr)` keeps working as `next_with_width(wave, freq, 0.5, sr)`, so the drum voices are unchanged.
- **Unison bank (`analog.rs`):**
  - Up to 7 copies of (osc1, osc2), detuned evenly from −d/2 to +d/2 cents and panned evenly from −width to +width (equal-power per copy).
  - Output is scaled by `1/sqrt(copies)`.
  - Sub and noise are once per voice, in the centre.
  - At note start with `unison > 1`, each copy gets a random start phase from the voice's `Noise`.
  - With `unison == 1` nothing is randomized and phases carry on as today. This is what keeps `EXPECTED` passing.
- **1-copy sounds:** `width` places osc 1 and osc 2 apart.
- **Voice signal chain:** bank (L, R), then a `VoiceFilter` per side, then `drive`, then the amp envelope. The pitch drop is applied at `start` (not on legato) and falls exponentially over `time`.
- **`SynthPreset::glide`, `gain`** and the envelopes keep their meaning.

- [ ] **Step 4: Run all tests**

Run: `cd /Users/alexanderquirk/code/groovebox && cargo test --lib 2>&1 | grep -E 'test result|FAILED|panicked'`
Expected: all pass, with `EXPECTED` unchanged.

- [ ] **Step 5: Build and commit**

Run: `cd /Users/alexanderquirk/code/groovebox && cargo build --release --all-targets 2>&1 | grep -c '^warning'`. Expected: `0`.
```bash
git add -A src && git commit -m "feat: unison, pulse wave, filter types, drive and pitch drop" -m "Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---

### Task 4: 4-operator FM

**Files:**
- Create: `src/audio/synth/fm.rs` (operators, the 8 algorithms, feedback, stereo detune copy)
- Modify: `src/audio/synth/presets.rs` (new `Fm`, `BASE_FM`, E-Piano and FM Bass re-expressed), `src/audio/synth/voice.rs`, `src/audio/synth/mod.rs`
- Modify: `ORIGINAL_SOUNDS` in the track tests (the two FM entries in the new form)

**Interfaces:**
- Consumes: `Engine`, `SynthPreset`, `BASE` (Task 3).
- Produces:
```rust
pub struct Fm {
    /// 1..=8: the classic 4-operator set. Operator 1 is always a carrier at the note's pitch.
    pub algorithm: u8,
    /// Operators 2, 3 and 4, as multiples of the note's frequency.
    pub ratios: [f32; 3],
    /// Operators 2, 3 and 4: how hard each one modulates, or how loud it is when it's a carrier.
    pub levels: [f32; 3],
    /// How hard the modulators push at note start (was `index`).
    pub amount: f32,
    /// Seconds for the brightness to settle (was `index_decay`).
    pub decay: f32,
    /// 0..=1 self-modulation. It must be audible on every FM sound (Task 5's knob test).
    pub feedback: f32,
    /// 0: one copy, centred. Above 0: two copies, one each side, this many cents apart.
    pub stereo_detune_cents: f32,
}
pub(crate) const BASE_FM: Fm; // algorithm 1, ratios [1,1,1], levels [1,0,0], amount 1, decay 0.5, feedback 0, no detune
```

- [ ] **Step 1: Re-express the two FM sounds, then write the failing tests**

In `ORIGINAL_SOUNDS` and `library()`:
- E-Piano becomes `Fm { algorithm: 1, ratios: [1.0, 1.0, 1.0], levels: [1.0, 0.0, 0.0], amount: 1.8, decay: 0.5, feedback: 0.0, stereo_detune_cents: 0.0 }`.
- FM Bass becomes the same with `amount: 3.0, decay: 0.25`.
- Algorithm 1 with operators 3 and 4 silent must reduce exactly to today's 2-operator formula, including the `0.2 + 0.8 * brightness` floor.

```rust
fn fm(f: Fm) -> SynthPreset { SynthPreset { engine: Engine::Fm(f), cutoff_hz: 12_000.0, ..BASE } }
const LOUD: Fm = Fm { ratios: [2.0, 3.0, 0.5], levels: [1.0, 1.0, 1.0], amount: 5.0, feedback: 1.0, ..BASE_FM };

#[test]
fn every_algorithm_stays_finite_and_bounded() {
    for algorithm in 1..=8 {
        let (l, r) = held_stereo(fm(Fm { algorithm, ..LOUD }), &[48, 55, 60, 64], 1.0);
        assert!(l.iter().chain(&r).all(|x| x.is_finite() && x.abs() <= 1.5), "algorithm {algorithm}");
        assert!(rms(&l) > 0.01, "algorithm {algorithm}");
    }
}

#[test]
fn the_algorithms_sound_different() {
    let prints: Vec<[f64; 3]> = (1..=8).map(|algorithm| fingerprint(&held_mid(fm(Fm { algorithm, ..LOUD }), &[60], 0.3))).collect();
    for i in 0..8 { for j in i + 1..8 { assert!(prints[i] != prints[j], "{} and {}", i + 1, j + 1); } }
}

#[test]
fn feedback_makes_a_brighter_sound() {
    let plain = held_mid(fm(BASE_FM), &[60], 0.3);
    let fed = held_mid(fm(Fm { feedback: 0.8, ..BASE_FM }), &[60], 0.3);
    assert!(brightness(&fed) > brightness(&plain));
}

#[test]
fn stereo_detune_spreads_an_fm_sound() {
    let (l, r) = held_stereo(fm(Fm { stereo_detune_cents: 12.0, ..BASE_FM }), &[60], 0.5);
    assert!(differ(&l, &r) > 0.05 * rms(&l));
    let (l, r) = held_stereo(fm(BASE_FM), &[60], 0.5);
    assert_eq!(l, r);
}
```

- [ ] **Step 2: Run the tests and confirm they fail**

Run: `cd /Users/alexanderquirk/code/groovebox && cargo test --lib 2>&1 | tail -20`
Expected: the new tests FAIL or don't compile until stubbed.

- [ ] **Step 3: Implement**

- **Operators:** four sine operators per voice, wired as the 8 classic 4-operator algorithms (1 = 4→3→2→1 stack, through to 8 = four carriers added together). Carriers are summed and normalized so the loudness doesn't jump between algorithms.
- **Modulation depth:** `amount × level × (0.2 + 0.8 × brightness)`, where brightness decays over `decay`. This matches today's formula.
- **Feedback:** put it on an operator that is audible in every algorithm.
- **Stereo detune:** when `stereo_detune_cents > 0`, render a second operator set detuned by that many cents, one copy per side. Otherwise L = R.

- [ ] **Step 4: Run all tests**

Run: `cd /Users/alexanderquirk/code/groovebox && cargo test --lib 2>&1 | grep -E 'test result|FAILED|panicked'`
Expected: all pass. `presets_sound_as_before` passes for E-Piano and FM Bass with `EXPECTED` unchanged.

- [ ] **Step 5: Build and commit**

Run: `cd /Users/alexanderquirk/code/groovebox && cargo build --release --all-targets 2>&1 | grep -c '^warning'`. Expected: `0`.
```bash
git add -A src && git commit -m "feat: 4-operator FM engine" -m "Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---

### Task 5: Engine knobs and Shape modulation

**Files:**
- Modify: `src/project/model.rs` (`engine`, `env_shape`, `lfo_shape`), `src/project/file.rs` (sanitize, tests)
- Modify: `src/audio/synth/presets.rs` (`EngineKind`, `engine_kind()`; retune Acid Bass and Acid Lead so they have an audible osc 2)
- Modify: `src/audio/synth/track.rs`, `src/audio/synth/voice.rs`, `src/audio/synth/analog.rs`, `src/audio/synth/fm.rs`
- Modify: `src/ui/pages.rs` (`engine_labels`, Env → Shape, LFO → Shape), `src/ui/tracks.rs` (second Sound row)

**Interfaces:**
- Consumes: `Engine`, `Analog`, `Fm` (Tasks 3–4); `library()`, `index_of` (Task 2).
- Produces:
  - `TrackParams.engine: [f32; 3]` (default `[0.5; 3]`), `TrackParams.env_shape: f32` (−1..=1, default 0), `TrackParams.lfo_shape: f32` (0..=1, default 0)
  - `pub enum EngineKind { Analog, Fm }` and `SynthPreset::engine_kind(&self) -> EngineKind`
  - `pub fn engine_labels(kind: EngineKind) -> [(&'static str, &'static str); 3]` in `src/ui/pages.rs`
- **Knob meanings:**
  - Analog: `engine[0]` = Shape, `[1]` = Detune, `[2]` = Width.
  - FM: `[0]` = Shape, `[1]` = Ratio, `[2]` = Feedback.
  - Shape on analog is pulse width when the sound has a pulse oscillator, otherwise the osc 1/osc 2 balance. Shape on FM is the FM amount.
  - Detune is the spread of the unison copies, or osc 2's detune on 1-copy sounds. Width is the copies' stereo spread, or osc 1 and osc 2 placed apart on 1-copy sounds.
  - Ratio shifts the modulator ratios from mellow to metallic. Feedback is FM feedback.
- **Shape rule:**
  - Each engine maps its Shape parameter to a 0..=1 value. The knob centred gives the sound's own value, and the knob moves it across 0..=1.
  - Env → Shape adds up to ±0.5 at the envelope's peak, following the amp envelope as Env → Filter does.
  - LFO → Shape adds up to ±0.5 × the LFO value.
  - The result is clamped to 0..=1 and then mapped back to the engine's parameter.
  - The mappings, and the ranges of Detune, Width, Ratio and Feedback, are the builder's choice.

- [ ] **Step 1: Write the failing tests**

```rust
// src/ui/pages.rs
#[test]
fn engine_labels_follow_the_engine() {
    let names = |k| engine_labels(k).map(|(l, _)| l);
    assert_eq!(names(EngineKind::Analog), ["Shape", "Detune", "Width"]);
    assert_eq!(names(EngineKind::Fm), ["Shape", "Ratio", "Feedback"]);
    assert!(engine_labels(EngineKind::Analog).iter().chain(&engine_labels(EngineKind::Fm)).all(|(_, h)| !h.is_empty()));
}

#[test]
fn env_and_lfo_pages_can_move_shape() {
    let labels = |page| knob_rows(page, TrackId::Lead).iter().map(|r| r.iter().map(|k| k.label).collect::<Vec<_>>()).collect::<Vec<_>>();
    assert_eq!(labels(Page::Env)[1], ["Env → Filter", "Env → Pitch", "Env → Shape"]);
    assert_eq!(labels(Page::Lfo)[0], ["→ Pitch", "→ Filter", "→ Volume", "→ Shape"]);
}
// and add "Env → Shape" to the bipolar list in defaults_sit_inside_knob_ranges

// src/project/file.rs (extend new_sound_fields_default_to_todays_sound, and:)
#[test]
fn old_files_have_centred_engine_knobs_and_no_shape_modulation() {
    let mut v = serde_json::to_value(Project::default()).unwrap();
    for key in ["engine", "env_shape", "lfo_shape"] {
        v["tracks"][1]["params"].as_object_mut().unwrap().remove(key);
    }
    let (_dir, path) = temp();
    std::fs::write(&path, v.to_string()).unwrap();
    let p = load(&path).unwrap().tracks[1].params;
    assert_eq!((p.engine, p.env_shape, p.lfo_shape), ([0.5; 3], 0.0, 0.0));
}

// src/audio/synth/track.rs
fn held_with(sound: usize, params: TrackParams, secs: f32) -> Vec<f32> {
    // Chords track, `params`, one note (48 for Bass-kind sounds, 60 otherwise), stereo interleaved
}

#[test]
fn every_engine_knob_changes_every_sound() {
    for (idx, sound) in library().iter().enumerate() {
        for knob in 0..3 {
            let at = |v| { let mut p = TrackParams::default(); p.engine[knob] = v; held_with(idx, p, 0.5) };
            let (low, high) = (at(0.1), at(0.9));
            assert!(differ(&low, &high) > 0.02 * rms(&low).max(rms(&high)), "{} knob {knob}", sound.name);
        }
    }
}

#[test]
fn lfo_to_shape_sweeps_the_pulse_width() {
    let pulse = analog(Analog { osc1: Wave::Pulse, osc_mix: 0.0, ..BASE_ANALOG });
    let mut tr = SynthTrack::new(Lead, SR);
    tr.set_sound(SynthPreset { cutoff_hz: 18_000.0, ..pulse });
    tr.set_params(&TrackParams { lfo_shape: 1.0, lfo_rate: /* about 2 Hz */ 0.3, ..TrackParams::default() });
    tr.note_on(45, 1.0);
    let s = render(&mut tr, 1.0);
    let duty = |a: f32| { let w = &s[(a * SR) as usize..((a + 0.05) * SR) as usize]; w.iter().filter(|x| **x > 0.0).count() as f32 / w.len() as f32 };
    let (lo, hi) = [0.1, 0.2, 0.3, 0.4, 0.5, 0.6].iter().map(|a| duty(*a)).fold((1.0f32, 0.0f32), |(l, h), d| (l.min(d), h.max(d)));
    assert!(hi - lo > 0.1, "duty {lo}..{hi}");
}

#[test]
fn env_to_shape_moves_with_each_note() {
    let e_piano = index_of(Chords, "E-Piano");
    let up = held_with(e_piano, TrackParams { env_shape: 1.0, ..TrackParams::default() }, 0.2);
    let down = held_with(e_piano, TrackParams { env_shape: -1.0, ..TrackParams::default() }, 0.2);
    assert!(brightness(&up) > brightness(&down));
}

#[test]
fn extreme_knobs_and_full_modulation_stay_finite_and_audible() {
    for (idx, sound) in library().iter().enumerate() {
        for v in [0.0, 1.0] {
            for env_shape in [-1.0, 1.0] {
                let p = TrackParams { engine: [v; 3], env_shape, lfo_shape: 1.0, lfo_rate: 1.0, ..TrackParams::default() };
                let s = held_with(idx, p, 0.5);
                assert!(s.iter().all(|x| x.is_finite() && x.abs() <= 1.5), "{} {v} {env_shape}", sound.name);
                assert!(rms(&s) > 1e-3, "{} {v} {env_shape}", sound.name);
            }
        }
    }
}
```

- [ ] **Step 2: Run the tests and confirm they fail**

Run: `cd /Users/alexanderquirk/code/groovebox && cargo test --lib 2>&1 | tail -20`
Expected: the new tests FAIL or don't compile until stubbed.

- [ ] **Step 3: Implement**

- **Knob rule:** apply the meanings and the Shape rule from the Interfaces block. Knobs at 0.5 with no modulation must reproduce the sound exactly, so `presets_sound_as_before` stays green.
- **Retune:** give Acid Bass and Acid Lead a quiet, slightly detuned second saw so that Detune, Width and Shape act on them. Only `library()` changes; `ORIGINAL_SOUNDS` keeps the originals.
- **Sound page UI:** for synth tracks, draw a second row of three knobs after the first, labelled by `engine_labels(library()[index_of(track, &sound)].engine_kind())`. Defaults are 0.5, double-click resets to 0.5, and the hints come from `engine_labels`.
- **Hints:**
  - "Env → Shape": "Each note pushes the sound's Shape one way, then it settles."
  - "→ Shape": "The LFO moves the sound's Shape: pulse-width wobble, brightness sweeps."
- **Sanitize:** clamp the new fields.

- [ ] **Step 4: Run all tests**

Run: `cd /Users/alexanderquirk/code/groovebox && cargo test --lib 2>&1 | grep -E 'test result|FAILED|panicked'`
Expected: all pass.

- [ ] **Step 5: Build, take snapshots and commit**

Run: `cd /Users/alexanderquirk/code/groovebox && cargo build --release --all-targets 2>&1 | grep -c '^warning'`. Expected: `0`.

Take snapshots of track 2 on page `sound`, then on page `env`. Expected:
- Sound page: the second row reads Shape, Detune, Width and fits the panel.
- Env page: the second row reads Env → Filter, Env → Pitch, Env → Shape.
```bash
git add -A src && git commit -m "feat: engine knobs and Shape modulation" -m "Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---

### Task 6: The Round 1 sounds — 17 new, retuned originals, level-matched

**Files:**
- Modify: `src/audio/synth/presets.rs` (17 new sounds; retune the originals where it helps)
- Modify: `src/audio/synth/track.rs` tests (library-wide sound checks)
- Modify: `src/audio/engine.rs` tests (`renders_faster_than_real_time` worst case; `chorus_send_adds_stereo_width` keeps a mono sound for its dry check)
- Modify: `examples/render_presets.rs` (stereo WAV per sound and kit; prints each sound's loudness against the median)

**Interfaces:**
- Consumes: everything from Tasks 2–5.
- Produces: `library()` holding exactly the 30 Round 1 sounds below.

- [ ] **Step 1: Write the failing tests**

```rust
// src/audio/synth/presets.rs (replaces library_lists_the_original_sounds_by_kind)
#[test]
fn library_holds_the_round_one_sounds_by_kind() {
    let names: Vec<_> = library().iter().map(|p| p.name).collect();
    assert_eq!(names, [
        "Sub Bass", "Acid Bass", "Pluck Bass", "FM Bass", "Reese Bass", "Fat Bass", "808 Bass",
        "E-Piano", "Tine Keys", "Lo-fi Keys", "Clav", "Bell Keys",
        "Organ", "House Organ",
        "Warm Pad", "Strings", "Supersaw Pad", "Wide Pad", "Glass Pad",
        "Saw Lead", "Square Lead", "Soft Sine", "Acid Lead", "Supersaw Lead", "PWM Lead",
        "Pluck", "Music Box", "Big Bell",
        "Rave Stab", "Brass Stab",
    ]);
}
// update kinds_with_no_sounds_are_left_out: every kind but Fx

#[test]
fn named_features_are_present() {
    let s = |n: &str| library().iter().find(|p| p.name == n).unwrap();
    let analog = |n: &str| match s(n).engine { Engine::Analog(a) => a, _ => panic!("{n} is not analog") };
    let fm = |n: &str| match s(n).engine { Engine::Fm(f) => f, _ => panic!("{n} is not FM") };
    assert!(analog("Reese Bass").unison >= 3 && s("Reese Bass").filter_type == FilterType::Lp24);
    assert!(s("Fat Bass").filter_type == FilterType::Lp24 && s("Fat Bass").drive > 0.0);
    assert!(s("808 Bass").pitch_drop.semitones > 0.0 && s("808 Bass").drive > 0.0);
    assert!(fm("Lo-fi Keys").amount > 0.0 && s("Lo-fi Keys").drive > 0.0);
    let clav = analog("Clav");
    assert!((clav.osc1 == Wave::Pulse || clav.osc2 == Wave::Pulse) && s("Clav").filter_type == FilterType::Bp);
    assert!(analog("Supersaw Pad").unison >= 5 && analog("Supersaw Lead").unison >= 5 && analog("Rave Stab").unison >= 3);
    let pwm = analog("PWM Lead");
    assert!(pwm.osc1 == Wave::Pulse || pwm.osc2 == Wave::Pulse);
    assert!(fm("Glass Pad").stereo_detune_cents > 0.0);
    for n in ["FM Bass", "E-Piano", "Tine Keys", "Bell Keys", "House Organ", "Music Box", "Big Bell", "Brass Stab"] { fm(n); }
    for p in library() {
        match p.engine {
            Engine::Analog(a) => assert!((1..=7).contains(&a.unison) && (0.05..=0.95).contains(&a.pulse_width), "{}", p.name),
            Engine::Fm(f) => assert!((1..=8).contains(&f.algorithm), "{}", p.name),
        }
    }
}

// src/audio/synth/track.rs  (port every_preset_is_finite_and_bounded_under_a_full_chord to library())
/// One note held for 1 s on a Chords track: 48 for Bass-kind sounds, 60 otherwise. Returns (left, right).
fn one_note(idx: usize) -> (Vec<f32>, Vec<f32>) { /* ... */ }

#[test]
fn every_sound_is_about_as_loud() {
    let level = |idx| { let (l, r) = one_note(idx); let mid: Vec<f32> = l.iter().zip(&r).map(|(a, b)| 0.5 * (a + b)).collect(); rms(&mid[..(0.5 * SR) as usize]) };
    let mut levels: Vec<f32> = (0..library().len()).map(level).collect();
    let mut sorted = levels.clone();
    sorted.sort_by(f32::total_cmp);
    let median = sorted[sorted.len() / 2];
    for (idx, l) in levels.drain(..).enumerate() {
        let db = 20.0 * (l / median).log10();
        assert!(db.abs() <= 4.0, "{} is {db:.1} dB from the median", library()[idx].name);
    }
}

#[test]
fn pads_supersaws_and_stabs_come_out_wide() {
    for p in library() {
        if p.kind != Kind::Pad && !["Supersaw Lead", "Rave Stab"].contains(&p.name) { continue; }
        let (l, r) = held_stereo(*p, &[48, 55, 60, 64], 1.0);
        let (l, r) = (&l[(0.5 * SR) as usize..], &r[(0.5 * SR) as usize..]);
        let mid: Vec<f32> = l.iter().zip(r).map(|(a, b)| 0.5 * (a + b)).collect();
        let side: Vec<f32> = l.iter().zip(r).map(|(a, b)| 0.5 * (a - b)).collect();
        assert!(rms(&side) > 0.15 * rms(&mid), "{} is too narrow", p.name);
    }
}

#[test]
fn no_sound_has_a_dc_offset() {
    for idx in 0..library().len() {
        let (l, r) = one_note(idx);
        let mean = l.iter().chain(&r).sum::<f32>() / (l.len() + r.len()) as f32;
        assert!(mean.abs() < 0.01, "{}: {mean}", library()[idx].name);
    }
}
```
In `src/audio/engine.rs`, change `renders_faster_than_real_time` to send three `SetPreset`s before playing:
- Chords: `index_of(Chords, "Supersaw Pad")`
- Lead: `index_of(Lead, "Supersaw Lead")`
- Bass: `index_of(Bass, "Reese Bass")`

Keep the 8-note chord and the `< 0.25` bound. If Saw Lead becomes wide, `chorus_send_adds_stereo_width` first sends `SetPreset` for a mono sound (Soft Sine) on Lead.

- [ ] **Step 2: Run the tests and confirm they fail**

Run: `cd /Users/alexanderquirk/code/groovebox && cargo test --lib 2>&1 | tail -20`
Expected: `library_holds_the_round_one_sounds_by_kind` and `named_features_are_present` FAIL.

- [ ] **Step 3: Design the sounds**

Add the 17 sounds (kind, engine and defining feature, from the spec):
- **Bass:**
  - Reese Bass: analog, unison, LP24
  - Fat Bass: analog, LP24, drive
  - 808 Bass: analog, pitch drop, drive
- **Keys:**
  - Tine Keys: FM
  - Lo-fi Keys: FM, drive
  - Clav: analog, pulse, band-pass
  - Bell Keys: FM
- **Organ:** House Organ: FM
- **Pad:**
  - Supersaw Pad: analog
  - Wide Pad: analog
  - Glass Pad: FM, stereo detune
- **Lead:**
  - Supersaw Lead: analog
  - PWM Lead: analog
- **Pluck & Bell:**
  - Music Box: FM
  - Big Bell: FM
- **Stab:**
  - Rave Stab: analog, unison
  - Brass Stab: FM

Retune the originals where width or body helps; Warm Pad and Strings at least get unison and width. Set every sound's `gain` so that `every_sound_is_about_as_loud` passes.

Use the render example to listen-proxy. It prints each sound's RMS against the median and the side/mid ratio. Check that no sound clips (peak ≤ 1.0 at default volume through the engine).

- [ ] **Step 4: Run all tests, including the release-only timing test**

Run: `cd /Users/alexanderquirk/code/groovebox && cargo test --lib 2>&1 | grep -E 'test result|FAILED|panicked'`
Expected: all pass.
Run: `cargo test --release --lib renders_faster_than_real_time 2>&1 | grep -E 'test result|took'`
Expected: `1 passed`.

- [ ] **Step 5: Build, render and commit**

Run: `cd /Users/alexanderquirk/code/groovebox && cargo build --release --all-targets 2>&1 | grep -c '^warning'`. Expected: `0`.
Run: `cargo run --release --example render_presets 2>&1 | tail -35`
Expected: 30 sound lines, each within ±4 dB of the median, and the stereo WAVs in `target/renders/`.
```bash
git add -A src examples && git commit -m "feat: 17 new sounds and fuller originals, level-matched" -m "Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---

### Task 7: Four new drum kits

**Files:**
- Modify: `src/audio/drums/kits.rs` (append 909, House, Trap, Techno; tests)
- Modify: `src/project/model.rs` (`KIT_COUNT = 7`)
- Modify: `examples/render_presets.rs` only if it doesn't already iterate `kits()`

**Interfaces:**
- Consumes: `KIT_COUNT` (Task 2).
- Produces: `kits()` returns 7 kits. Indices 0–2 are unchanged, so old projects keep their kit.

- [ ] **Step 1: Write the failing tests**

```rust
// src/audio/drums/kits.rs
#[test]
fn kit_names() {
    assert_eq!(kits().iter().map(|k| k.name).collect::<Vec<_>>(), ["808", "Tight", "Lo-fi", "909", "House", "Trap", "Techno"]);
    assert_eq!(kits().len(), KIT_COUNT);
}

#[test]
fn every_kit_is_finite_bounded_and_about_as_loud() {
    // For each kit: a DrumTrack at 48 kHz plays one bar (kick on beats, clap on 2 and 4, closed hat
    // on off-beats, at 120 BPM). Every sample is finite with peak <= 1.5, and the bar's RMS is within
    // 4 dB of the 808 kit's.
}
```

- [ ] **Step 2: Run the tests and confirm they fail**

Run: `cd /Users/alexanderquirk/code/groovebox && cargo test --lib kits 2>&1 | tail -8`
Expected: `kit_names` FAILS.

- [ ] **Step 3: Implement**

Add the four kits on the existing `DrumSound` fields:
- **909:** punchy kick with click, bright hats.
- **House:** round kick, crisp clap.
- **Trap:** long booming kick, tight snare and clap.
- **Techno:** hard, short, driven.

Set `KIT_COUNT = 7`.

- [ ] **Step 4: Run all tests**

Run: `cd /Users/alexanderquirk/code/groovebox && cargo test --lib 2>&1 | grep -E 'test result|FAILED|panicked'`
Expected: all pass.

- [ ] **Step 5: Build, render and commit**

Run: `cd /Users/alexanderquirk/code/groovebox && cargo build --release --all-targets 2>&1 | grep -c '^warning'`. Expected: `0`.
Run: `cargo run --release --example render_presets 2>&1 | tail -10`. Expected: 7 kit renders.
```bash
git add -A src examples && git commit -m "feat: 909, House, Trap and Techno drum kits" -m "Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```
