# Sound Shaping Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Give every track SLOOP-style sound shaping: an envelope with filter/pitch routing, a tempo-syncable LFO, an insert effect, Cutoff/Resonance and a chorus send, on tabbed pages of knobs.

**Architecture:**
- New settings live in `TrackParams`, which stays `Copy`, so the existing `SetTrackParams` command carries them.
- Building blocks are small DSP units under `src/audio/dsp/` (smoother, LFO, delay line, insert, chorus).
- `SynthTrack` owns one LFO and the smoothed Cutoff/Resonance, and passes a per-sample `VoiceMod` to each voice.
- The engine puts an `Insert` before each track filter and adds a global stereo chorus send.
- The UI splits the track panel into pages driven by small tables of knob specs.

**Tech Stack:** Rust 2024, eframe/egui 0.38, cpal 0.18, fundsp 0.23, rtrb 0.4, serde.

**Spec:** `docs/superpowers/specs/2026-12-16-sound-shaping-design.md`

## Global Constraints

- No new dependencies.
- The audio-thread rules from the original design hold:
  - `Engine::render` and everything it calls never allocate, free, lock or block.
  - Every buffer (delay lines included) is allocated in a `new` constructor.
- Output stays finite and within ±1.0 with every control at its maximum.
- Defaults reproduce today's sound:
  - Every amount and send is 0 and the insert is Off.
  - Cutoff, Resonance, Attack, Decay, Sustain and Release sit at 0.5.
  - With all-default params every preset renders as it does today.
- `TrackParams` stays `Copy`.
- Old `.groove` files load; `sanitize` clamps every new field; unknown enum names fall back to their default.
- Pages, in this order: Sound, Env, LFO, Insert, Sends. At most four knobs per row. Every knob has a plain-words hover hint. Synth terms keep their standard meaning.
- `cargo build --release --all-targets` shows 0 warnings, and `cargo test` passes.
- GUI checks use only the snapshot hook (`GROOVEBOX_SNAPSHOT=/path.bmp`, which opens without focus). Never launch the app normally.
- Every commit message ends with `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`.
- Never more than 4 processes at once, counting subagents and background jobs.

## Review Focus

1. **Moving a knob or switching insert type while notes play** should never click. Tests: `knob_moves_are_smoothed` and `type_change_crossfades` (Task 4), `volume_drop_fades_out` (Task 5).
2. **Every modulation at its extreme at once** (highest note, Env → Pitch and LFO → Pitch up, Cutoff, Resonance and both filter amounts at max) should stay finite and bounded, with no NaN from the filter and no oscillator above Nyquist. Test: `extreme_modulation_stays_finite` (Task 3).
3. **A synced LFO during the count-in** (negative transport ticks) **and after a tempo change** should stay locked to the beat. Test: `synced_lfo_follows_the_playhead` (Task 5), with count-in.
4. **Note trigger with chords and mono legato:** a second key while one is held must not restart the LFO. Test: `note_trigger_ignores_notes_while_one_is_held` (Task 3).
5. **CPU with everything on** (all four tracks, modulation inserts, 8 chord voices) must stay well under real time. Test: `renders_faster_than_real_time` (Task 5, release builds only).

---

### Task 1: Sound settings in the project file

**Files:**
- Create: `src/project/sound.rs`
- Modify: `src/project/mod.rs` (add `pub mod sound;`, re-export its items)
- Modify: `src/project/model.rs` (`TrackParams` and its `Default`, near lines 154–184)
- Modify: `src/project/file.rs` (`sanitize_params`, tests)

**Interfaces:**
- Produces, in `src/project/sound.rs`:
  - Four enums: `LfoSync`, `LfoWave`, `LfoTrigger`, `InsertType`. Each derives `Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize`. Each has `pub const ALL` and `pub fn name(self) -> &'static str`. The first variant is `#[default]` and `#[serde(other)]`.
  - `LfoSync`: `Off, Bars4, Bars2, Bar1, Half, Quarter, Eighth, EighthTriplet, Sixteenth, SixteenthTriplet, ThirtySecond`.
    - `name()`: "Off", "4 bars", "2 bars", "1 bar", "1/2", "1/4", "1/8", "1/8T", "1/16", "1/16T", "1/32".
    - `pub fn ticks(self) -> Option<u32>`: None for Off, then 1536, 768, 384, 192, 96, 48, 32, 24, 16, 12.
  - `LfoWave`: `Sine, Triangle, Saw, Square, SampleHold`. `name()`: "Sine", "Triangle", "Saw", "Square", "S&H".
  - `LfoTrigger`: `Free, Note`. `name()`: "Free", "Note".
  - `InsertType`: `Off, Soft, Hard, Fold, Fuzz, Crush, Phaser, Flanger, Chorus`.
    - `pub const INSERT_TYPES: usize = 9;`
    - `pub fn index(self) -> usize` gives the position in `ALL`.
    - `pub fn default_knobs(self) -> [f32; 3]`:
      - Off and the four distortions: `[0.5, 0.5, 0.5]`.
      - Crush: `[0.6, 0.4, 1.0]`.
      - Phaser, Flanger, Chorus: `[0.3, 0.5, 0.3]`.
- Produces, new `TrackParams` fields (all `f32` are 0..=1 unless noted), in this order after `decay`:
  - `cutoff: 0.5`, `resonance: 0.5`, `sustain: 0.5`
  - `env_filter: 0.0` and `env_pitch: 0.0` (both −1..=1)
  - `lfo_rate: 0.5`, `lfo_sync: Off`, `lfo_wave: Sine`, `lfo_trigger: Free`
  - `lfo_pitch: 0.0`, `lfo_filter: 0.0`, `lfo_volume: 0.0`
  - `insert: Off`, `insert_knobs: [[f32; 3]; INSERT_TYPES]` = `InsertType::ALL.map(InsertType::default_knobs)`, `insert_mix: 1.0`
  - `chorus: 0.0`
  - The existing `decay` doubles as the synth envelope's Decay.
- Produces `impl TrackParams { pub fn active_insert_knobs(&self) -> [f32; 3] }`, which returns `insert_knobs[insert.index()]`.

- [ ] **Step 1: Write the failing tests** in `src/project/file.rs` tests:

```rust
#[test]
fn new_sound_fields_default_to_todays_sound() {
    let p = TrackParams::default();
    assert_eq!((p.cutoff, p.resonance, p.sustain), (0.5, 0.5, 0.5));
    assert_eq!((p.env_filter, p.env_pitch, p.lfo_pitch, p.lfo_filter, p.lfo_volume, p.chorus), (0.0, 0.0, 0.0, 0.0, 0.0, 0.0));
    assert_eq!((p.insert, p.insert_mix, p.lfo_sync, p.lfo_trigger), (InsertType::Off, 1.0, LfoSync::Off, LfoTrigger::Free));
    assert_eq!(p.insert_knobs[InsertType::Crush.index()], [0.6, 0.4, 1.0]);
}

#[test]
fn old_files_load_with_default_sound_fields() {
    let mut v = serde_json::to_value(Project::default()).unwrap();
    let params = v["tracks"][0]["params"].as_object_mut().unwrap();
    for key in ["cutoff", "resonance", "sustain", "env_filter", "env_pitch", "lfo_rate", "lfo_sync", "lfo_wave",
                "lfo_trigger", "lfo_pitch", "lfo_filter", "lfo_volume", "insert", "insert_knobs", "insert_mix", "chorus"] {
        assert!(params.remove(key).is_some(), "{key} should exist");
    }
    let p = load_json(&v);   // helper: write v to a temp .groove and file::load it
    assert_eq!(p.tracks[0].params, TrackParams::default());
}

#[test]
fn sound_fields_round_trip() { /* lfo_sync Sixteenth, lfo_wave SampleHold, insert Fuzz,
    insert_knobs[Fuzz][0] = 0.9, env_pitch -0.5, chorus 0.3 on track 2 → save, load, assert equal */ }

#[test]
fn unknown_sound_names_fall_back() {
    // "lfo_sync": "Bogus", "lfo_wave": "Bogus", "lfo_trigger": "Bogus", "insert": "Reverse" → Off, Sine, Free, Off
}

#[test]
fn each_insert_type_keeps_its_own_knobs() {
    let mut p = TrackParams { insert: InsertType::Fuzz, ..TrackParams::default() };
    p.insert_knobs[InsertType::Fuzz.index()] = [0.9, 0.2, 0.4];
    p.insert = InsertType::Crush;
    assert_eq!(p.active_insert_knobs(), InsertType::Crush.default_knobs());
    p.insert = InsertType::Fuzz;
    assert_eq!(p.active_insert_knobs(), [0.9, 0.2, 0.4]);
}

#[test]
fn out_of_range_sound_values_are_clamped() {
    // env_filter 3.0 → 1.0, env_pitch -9.0 → -1.0, cutoff 7.0 → 1.0, insert_knobs[1][2] = -2.0 → 0.0, insert_mix 5.0 → 1.0
}
```

- [ ] **Step 2: Run the tests to check they fail**

Run: `cargo test --lib project::file`
Expected: compile errors for the missing fields and types.

- [ ] **Step 3: Implement** `sound.rs`, the new fields and `Default`, `active_insert_knobs`, and clamping in `sanitize_params`:
  - `env_filter` and `env_pitch` clamp to −1..=1; every other new `f32` (each `insert_knobs` entry included) clamps to 0..=1.
  - Non-finite values become the default.
  - If `#[serde(other)]` on a unit variant of an externally tagged enum won't compile, use a small custom `Deserialize` that maps unknown strings to the default, and ledger it.

- [ ] **Step 4: Run the tests to check they pass**

Run: `cargo test`
Expected: all pass, 0 warnings.

- [ ] **Step 5: Commit**

```bash
git add src/project && git commit -m "feat: sound-shaping settings in the project file" -m "Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---

### Task 2: Modulation building blocks

**Files:**
- Modify: `src/audio/params.rs`
- Create: `src/audio/dsp/smooth.rs`, `src/audio/dsp/lfo.rs`, `src/audio/test_util.rs`
- Modify: `src/audio/dsp/mod.rs`, `src/audio/mod.rs` (`#[cfg(test)] pub mod test_util;`)

**Interfaces:**
- Consumes: `LfoSync::ticks`, `LfoWave` (Task 1).
- Produces, in `params.rs`:
  - `pub const FLAT_Q: f32 = 0.7;` and `pub const MAX_Q: f32 = 10.0;` (the Resonance cap; tune it if Task 3's bound test needs that, and ledger the change).
  - `pub fn centred(knob: f32, min: f32, mid: f32, max: f32) -> f32`: linear from `min` to `mid` over the left half and from `mid` to `max` over the right half. It returns `mid` **bit-exactly** at 0.5, so compute each half as `mid + (end - mid) * t`.
  - `pub fn octaves(knob: f32, each_side: f32) -> f32`: the multiplier `2^(each_side·(2k−1))`, exactly 1.0 at 0.5.
  - `pub fn lfo_hz(sync: LfoSync, rate_knob: f32, bpm: f32) -> f32`:
    - Synced: `bpm / 60 · 96 / ticks`.
    - Off: `0.1 · 200^rate_knob` (0.1 to 20 Hz).
- Produces, in `dsp/smooth.rs`, `pub struct Smoothed` (a one-pole smoother):
  - `new(value: f32, time_s: f32, sample_rate: f32) -> Self`
  - `set(&mut self, target: f32)`
  - `next(&mut self) -> f32`
  - `target(&self) -> f32`
  - Once within 1e-6 of its target it snaps there, so a settled smoother returns the target exactly.
- Produces, in `dsp/lfo.rs`, `pub struct Lfo`:
  - `new(seed: u32) -> Self`
  - `restart(&mut self)`: phase 0, and a new S&H value.
  - `lock(&mut self, phase: f32)`
  - `next(&mut self, wave: LfoWave, hz: f32, sample_rate: f32) -> f32`: returns the value at the current phase, then advances.
  - All waves span −1..=1:
    - Sine starts at 0 rising.
    - Square is +1 for the first half and −1 for the second.
    - Saw rises from −1 to +1.
    - Triangle peaks at phase 0.25.
    - S&H takes a new random value (from `dsp::osc::Noise`) each time the phase wraps.
- Produces, in `test_util.rs`:
  - `rms(&[f32]) -> f32`
  - `peak(&[f32]) -> f32`
  - `brightness(&[f32]) -> f32`: `rms(first difference) / rms`.
  - `zero_crossings(&[f32]) -> usize`
  - `fingerprint(&[f32]) -> [f64; 3]`: sum of squares, sum of `|x|`, and `Σ x·i / n`.

- [ ] **Step 1: Write the failing tests**
  - `params.rs`:
    - `centred(0.0, 0.7, 2.0, 10.0) == 0.7`, `centred(0.5, 0.7, 2.0, 10.0) == 2.0`, `centred(1.0, 0.7, 2.0, 10.0) == 10.0`.
    - `(centred(0.25, 0.7, 2.0, 10.0) - 1.35).abs() < 1e-6`.
    - `centred(0.2, 0.0, 0.0, 1.0) == 0.0`.
    - `octaves(0.5, 3.0) == 1.0`, `octaves(1.0, 3.0) == 8.0`, `octaves(0.0, 3.0) == 0.125`.
    - `lfo_hz(Quarter, 0.0, 120.0) == 2.0`, `lfo_hz(Bar1, 0.0, 120.0) == 0.5`, `lfo_hz(EighthTriplet, 0.0, 120.0) == 6.0`.
    - `lfo_hz(Off, 0.0, 120.0)` within 1e-6 of 0.1; `lfo_hz(Off, 1.0, 120.0)` within 1e-3 of 20.0.
  - `smooth.rs`:
    - `smoothed_starts_at_its_value`: `next()` returns 0.3 exactly, 100 times.
    - `smoothed_moves_gradually`: time 10 ms at 48 kHz, `set(1.0)` from 0: the first step is < 0.1.
    - `smoothed_settles_exactly`: after 1 s, `next() == 1.0`.
  - `lfo.rs`, all at hz 1 and sample rate 1000 unless noted:
    - `sine_peaks_a_quarter_in`: sample 250 within 1e-3 of 1.0, sample 750 within 1e-3 of −1.0.
    - `square_is_high_then_low`: samples 0..500 are +1 and 500..1000 are −1.
    - `lock_sets_the_phase`: `lock(0.5)`, then Square gives −1.
    - `restart_goes_back_to_the_start`: Square after 600 samples gives −1; `restart()`, then +1.
    - `sample_and_hold_changes_once_per_cycle`: hz 10, so 100 samples a cycle. Constant within each cycle; at least 2 distinct values over 5 cycles; all in −1..=1.
    - `every_wave_stays_in_range`.

- [ ] **Step 2: Run them to check they fail**

Run: `cargo test --lib audio::`
Expected: compile errors for the missing items.

- [ ] **Step 3: Implement the items in the Interfaces block.**

- [ ] **Step 4: Run them to check they pass**

Run: `cargo test`
Expected: all pass, 0 warnings.

- [ ] **Step 5: Commit**

```bash
git add src/audio && git commit -m "feat: smoother, LFO and knob mappings for sound shaping" -m "Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---

### Task 3: Synth voices with envelope, filter and LFO controls

**Files:**
- Modify: `src/audio/synth/voice.rs` (`render`, around lines 60–123)
- Modify: `src/audio/synth/track.rs` (fields, `set_shape` → `set_params`, `render`, `note_on`, tests)

**Interfaces:**
- Consumes: everything Task 2 produces, and the `TrackParams` fields from Task 1.
- Produces, in `voice.rs`:

```rust
/// What every voice of a track reads this sample.
#[derive(Clone, Copy)]
pub(super) struct VoiceMod {
    pub amp_env: AdsrParams,
    pub cutoff_hz: f32,      // preset cutoff × Cutoff knob, smoothed
    pub resonance: f32,      // Q from the Resonance knob, smoothed
    pub env_filter_oct: f32, // 4 × env_filter
    pub env_pitch_semi: f32, // 12 × env_pitch
    pub lfo_filter_oct: f32, // 3 × lfo_filter × this sample's LFO value
    pub lfo_pitch_semi: f32, // 2 × lfo_pitch × this sample's LFO value
}
// SynthVoice::render(&mut self, p: &SynthPreset, m: &VoiceMod, sample_rate: f32) -> f32
```

- Produces, in `track.rs`:
  - `pub fn set_params(&mut self, p: &TrackParams)` replaces `set_shape` and stores the knobs.
  - `pub fn set_tempo(&mut self, bpm: f32)`
  - `pub fn sync_lfo(&mut self, transport_tick: Option<f64>)`: called once per audio block. `Some(tick)` means playing, where `tick` is the transport tick at the block's start.
  - `render(&mut self) -> f32` keeps its signature.
- The mappings:
  - Attack, Decay and Release use `preset value × knob_scale(knob)`.
  - Sustain uses `centred(knob, 0, preset, 1)`.
  - Cutoff uses `preset.cutoff_hz × octaves(knob, 3.0)`.
  - Resonance uses `centred(knob, FLAT_Q, preset.resonance, MAX_Q.max(preset.resonance))`.
  - Tremolo multiplies the track's output by `1 − lfo_volume·(1 − lfo)/2`.
  - LFO hz is `lfo_hz(lfo_sync, lfo_rate, bpm)`.

- [ ] **Step 1: Pin today's sound.** This test passes on first run by design: it guards the refactor.
  - Add `presets_sound_as_before` to `track.rs` tests. For every synth track and preset:
    - Build `SynthTrack::new` at 44.1 kHz.
    - Play notes 60, 64 and 67 at velocity 0.8, render 0.3 s, release, then render 0.3 s more.
    - Compare `fingerprint` against a table `EXPECTED: &[(&str, [f64; 3])]`, within 1e-6 relative.
  - Start with an empty table and have the test print each `("name", [a, b, c]),` line.
  - Run `cargo test --lib presets_sound_as_before -- --nocapture`, paste the printed lines into `EXPECTED`, and run again.
  - Expected: PASS. Commit with the message `test: pin today's preset sound`.

- [ ] **Step 2: Write the failing tests** in `track.rs`. Helpers:
  - `play(track, preset, params, secs)`: builds the track, calls `set_tempo(120.0)` and `set_params(&params)`, holds note 60, renders in 128-sample blocks, and calls `sync_lfo(None)` before each block.
  - Make `presets_sound_as_before` call `set_params(&TrackParams::default())` and `set_tempo(120.0)` before playing. The pinned numbers must not change.

  Tests:
  - `cutoff_knob_darkens_and_brightens`: on Saw Lead, `brightness` at cutoff 0.0 < at 0.5 < at 1.0.
  - `sustain_knob_sets_the_held_level`: on a preset whose sustain is strictly between 0 and 1, sustain knob 0.0 → rms over 1.0–1.2 s is < 1% of rms with the knob at 0.5.
  - `env_to_filter_opens_and_closes`: during the held note, brightness at env_filter +1 > at 0 > at −1.
  - `env_to_pitch_bends_up_an_octave`: on Soft Sine with sustain 1.0, env_pitch 1.0 gives 1.8–2.2× the `zero_crossings` of env_pitch 0 over 0.3–0.5 s.
  - `lfo_to_volume_follows_the_wave`: Square, lfo_volume 1, sync Quarter, Free. `sync_lfo(Some(0.0))`, then 10 ms has rms > 0.01. `sync_lfo(Some(48.0))`, then the next 10 ms has rms < 1e-4.
  - `free_synced_lfo_keeps_running_when_stopped`: same settings. `sync_lfo(Some(0.0))` once, then `sync_lfo(None)` before every block. 0.0–0.2 s is loud; 0.26–0.30 s is silent.
  - `note_trigger_restarts_the_lfo`: same settings with Trigger Note.
    - Hold a note for 0.3 s; the end is silent.
    - Release, then press a new note: its first 10 ms are loud.
    - Same with Free: the first 10 ms stay silent.
  - `note_trigger_ignores_notes_while_one_is_held`: on Chords (poly) with Trigger Note, hold 60 for 0.3 s, then press 64: the next 10 ms stay silent.
  - `lfo_to_filter_moves_brightness`: Square, lfo_filter 1. Brightness after `sync_lfo(Some(0.0))` > after `sync_lfo(Some(48.0))`.
  - `preset_change_keeps_knob_positions`: `set_params` with cutoff 0.0, then `set_preset(1)`, must render samples identical to a fresh track with `set_preset(1)` then the same `set_params`.
  - `extreme_modulation_stays_finite`, on every synth track and preset:
    - Pitch 127 with env_pitch, lfo_pitch, lfo_filter, env_filter, resonance and cutoff all at 1.0.
    - Then pitch 0 with the amounts at −1 and the knobs at 0.
    - All samples are finite and `peak < 8.0`.

- [ ] **Step 3: Run them to check they fail**

Run: `cargo test --lib audio::synth`
Expected: compile errors (`set_params`, `set_tempo`, `sync_lfo`).

- [ ] **Step 4: Implement.**
  - `SynthTrack` gets new fields:
    - the stored `TrackParams`
    - `cutoff: Smoothed` and `resonance: Smoothed`, at 10 ms
    - `lfo: Lfo`
    - `bpm: f32`, default 120
  - `set_params` and `set_preset` both recompute `amp_env` and the smoother targets from the stored knobs and the current preset.
  - `render` takes one LFO value per sample, builds a `VoiceMod`, sums the voices, then applies tremolo.
  - `sync_lfo`: lock the phase to `(tick / ticks).rem_euclid(1.0)`, but only when the trigger is Free, Sync is not Off, and `tick` is `Some`.
  - `note_on` with Trigger Note restarts the LFO only when no voice is gated (poly) or the stack is empty (mono).
  - In `SynthVoice::render`:
    - Take the amp envelope's value first.
    - The playing frequency is `(self.freq · exp2((env_pitch_semi·amp + lfo_pitch_semi)/12)).min(0.45·sample_rate)`.
    - The cutoff is `(cutoff_hz · exp2(env_filter_oct·amp + lfo_filter_oct) + p.filter_env_hz · env).clamp(20, 18_000)`.
    - Keep the final product in today's order: `filtered * amp * self.velocity * p.gain`.
  - Remove `set_shape` and update its test caller (`track.rs` around line 262). `engine.rs` is changed in Task 5; until then, make the engine call `set_params(&params)` where it called `set_shape`.

- [ ] **Step 5: Run them to check they pass**

Run: `cargo test`
Expected: all pass, `presets_sound_as_before` included, with 0 warnings.

- [ ] **Step 6: Commit**

```bash
git add src/audio && git commit -m "feat: envelope, filter and LFO controls on synth tracks" -m "Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---

### Task 4: Insert effects

**Files:**
- Create: `src/audio/dsp/delay_line.rs`, `src/audio/dsp/insert.rs`
- Modify: `src/audio/dsp/mod.rs`

**Interfaces:**
- Consumes: `InsertType` (Task 1), `Smoothed` (Task 2).
- Produces `pub struct DelayLine`:
  - `new(max_samples: usize) -> Self`
  - `write(&mut self, x: f32)`
  - `read(&self, delay_samples: f32) -> f32`: linear interpolation, clamped to the buffer.
- Produces `pub struct Insert`:
  - `new(sample_rate: f32) -> Self` allocates a 30 ms delay line.
  - `set(&mut self, kind: InsertType, knobs: [f32; 3], mix: f32)`
  - `process(&mut self, x: f32) -> f32`
- Knob meanings (A, B, C):
  - **Soft, Hard, Fold, Fuzz:**
    - A, Drive: input gain ×1 to ×50, exponential.
    - B, Tone: a low-pass after the shaper, about 800 Hz to 18 kHz.
    - C, Level: output gain chosen so 0.5 is about as loud as the dry sound.
    - Soft is `tanh`, Hard clips, Fold is a wavefolder, Fuzz is high-gain asymmetric clipping.
  - **Crush:**
    - A, Bits: 16 down to 1, continuous, mid-tread so silence stays silent.
    - B, Rate: sample-and-hold from the full rate down to 689 Hz, exponential.
    - C, Low-pass: at 1.0 it is bypassed; lower values darken it, down to about 1 kHz.
  - **Phaser, Flanger, Chorus:**
    - A, Rate: an internal sine LFO from 0.05 to 5 Hz, exponential.
    - B: Depth.
    - C, Feedback: up to 0.85 for Phaser and Flanger, and up to 0.5 for Chorus.
    - The wet signal is `0.5 · (x + modulated)`, so Mix 1 still sounds like the effect.
    - Builder's ranges: Flanger 0.3–5 ms, Chorus 8–25 ms, Phaser 4 all-pass stages from 200 Hz to 4 kHz.
- Mix and type changes:
  - `out = x + (wet − x) · mix · fade`.
  - Mix and A, B, C are smoothed over 10 ms.
  - A type change fades the effect out over 5 ms, switches type, resets the effect's state, and fades back in.
  - Type Off with no fade in progress returns `x` untouched.

- [ ] **Step 1: Write the failing tests** in `insert.rs`, at 44.1 kHz. Each test lets the insert settle for 0.1 s after `set` before measuring, unless it is measuring a change.
  - `off_is_bit_identical`: noise in, `y == x` for every sample.
  - `mix_zero_is_dry`: for every type, mix 0 gives `y == x` exactly.
  - `every_type_is_finite_and_bounded`: for every type except Off, every A, B, C in {0, 1}, and mix in {0.5, 1}:
    - Input: 1 s of a full-scale saw plus noise, clamped to ±1.
    - All output finite, `peak <= 4.0`.
  - `drive_adds_harmonics`: for Soft, Hard, Fold and Fuzz, on a 0.3-amplitude 220 Hz sine, brightness at Drive 1 is greater than at Drive 0.
  - `distortion_centre_is_about_dry_loudness`: for the four distortions at knobs `[0.5, 0.5, 0.5]` on the same sine, `rms_out / rms_in` is in 0.5..=2.0.
  - `crush_one_bit_has_at_most_three_levels`: Crush with `[1.0, 0.0, 1.0]` on a 0.8 sine gives at most 3 distinct output values. The spec says two levels, but a mid-tread grid that keeps silence silent gives three at 1 bit (−1, 0, +1). This is deliberate: a mid-rise grid would put a constant DC offset on a silent track.
  - `crush_rate_holds_samples`: Crush with `[0.0, 1.0, 1.0]` on noise gives 600 to 700 value changes per second.
  - `type_change_crossfades`: switch Soft to Fuzz on a 50 Hz, 0.3-amplitude sine. Over the 20 ms around the switch, the max sample-to-sample step is `<= 0.05`.
  - `knob_moves_are_smoothed`: on Soft, Drive jumps from 0 to 1 on the same sine; the max sample-to-sample step is `<= 0.05`.
  - `modulation_types_change_the_sound`: Phaser, Flanger and Chorus at their default knobs, on noise, give `rms(y − x) > 0.05 · rms(x)`.
  - `delay_line_reads_back_what_was_written`: write an impulse; `read(10.0)` returns it 10 samples later, and `read(10.5)` returns half of it 10 and 11 samples later.

- [ ] **Step 2: Run them to check they fail**

Run: `cargo test --lib audio::dsp::insert audio::dsp::delay_line`
Expected: compile errors.

- [ ] **Step 3: Implement** `DelayLine` and `Insert` as specified.

- [ ] **Step 4: Run them to check they pass**

Run: `cargo test`
Expected: all pass, 0 warnings.

- [ ] **Step 5: Commit**

```bash
git add src/audio/dsp && git commit -m "feat: insert effects (distortion, crush, phaser, flanger, chorus)" -m "Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---

### Task 5: Engine wiring and the chorus send

**Files:**
- Create: `src/audio/dsp/chorus.rs`
- Modify: `src/audio/engine.rs` (`Engine` fields, `new`, `render`, `drain_commands`, `mix_frame`, tests)

**Interfaces:**
- Consumes: `Insert` (Task 4), `DelayLine` and `Smoothed`, and `SynthTrack::{set_params, set_tempo, sync_lfo}` (Task 3).
- Produces `pub struct StereoChorus`:
  - `new(sample_rate: f32) -> Self`
  - `process(&mut self, x: f32) -> (f32, f32)`: mono in, two delay taps modulated in quadrature.
  - Fixed rate and depth, chosen by the builder.
- Engine changes:
  - New fields: `inserts: [Insert; 4]`, `chorus: StereoChorus`, and a private per-track `TrackLevels { volume, reverb, delay, chorus: Smoothed }` at 10 ms.
  - `SetTrackParams` calls `inserts[i].set(params.insert, params.active_insert_knobs(), params.insert_mix)` and sets the level targets. Synth tracks also get `set_params(&params)`.
  - `SetTempo` also calls `set_tempo` on every synth.
  - In `render`, before `seq.advance`, take `let tick = self.seq.is_playing().then(|| self.seq.abs_tick());` and call `sync_lfo(tick)` on every synth.
  - Per track in `mix_frame`: raw → insert → track filter → × `volume_gain(volume.next())`, then into the dry mix and the reverb, delay and chorus sends.
  - The chorus output joins the mix next to delay and reverb. It does not feed the reverb.

- [ ] **Step 1: Write the failing tests** in `engine.rs` tests:
  - `chorus_send_adds_stereo_width`: hold a Lead note with every send at 0: L equals R for every sample. With chorus 1.0, some samples differ by > 1e-3.
  - `insert_changes_the_track`: Bass held with insert Fuzz and Drive 1 differs from the same render with Off (rms of difference > 0.01).
  - `drums_get_the_insert`: a kick through Crush `[1.0, 1.0, 1.0]` differs from Off.
  - `volume_drop_fades_out`: hold a Lead note, then set volume 0. Rms over the first 2 ms after is > 10% of rms before; rms over 50–60 ms after is < 1e-4.
  - `synced_lfo_follows_the_playhead`: Lead with Square, lfo_volume 1, sync Quarter and Free, at tempo 120. `Play { count_in: false }` and hold a note: 0.05–0.2 s is loud and 0.30–0.45 s is silent. Repeat with `count_in: true`: the same windows, measured from Play.
  - Extend `output_never_exceeds_full_scale`: every new control at its maximum on every track. That means insert Fuzz with knobs `[1, 1, 1]`, every send at 1, resonance 1, every amount at 1, and LFO S&H at rate 1.
  - `renders_faster_than_real_time`, marked `#[cfg_attr(debug_assertions, ignore = "timing needs a release build")]`:
    - Chords holds 8 notes, plus Lead, Bass and a drum pattern, all playing.
    - Inserts: Chorus on Chords, Flanger on Lead, Fuzz on Bass, Crush on drums. Every send and amount at 0.5.
    - Rendering 1 s takes < 0.25 s of wall-clock time.

- [ ] **Step 2: Run them to check they fail**

Run: `cargo test --lib audio::engine`
Expected: `chorus_send_adds_stereo_width`, `insert_changes_the_track`, `drums_get_the_insert`, `volume_drop_fades_out` and `synced_lfo_follows_the_playhead` FAIL.

- [ ] **Step 3: Implement** the engine changes and `StereoChorus`.

- [ ] **Step 4: Run them to check they pass**

Run: `cargo test && cargo test --release --lib renders_faster_than_real_time`
Expected: all pass, the timing test included, with 0 warnings.

- [ ] **Step 5: Commit**

```bash
git add src/audio && git commit -m "feat: insert and chorus send on every track" -m "Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---

### Task 6: Track panel pages

**Files:**
- Create: `src/ui/pages.rs` (page list, knob tables, hints, insert labels)
- Modify: `src/ui/mod.rs`, `src/ui/tracks.rs` (render the tabs and pages), `src/ui/snapshot.rs` (`GROOVEBOX_SNAPSHOT_PAGE`)

**Interfaces:**
- Consumes: the `TrackParams` fields and the `sound.rs` enums (Task 1).
- Produces:

```rust
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Page { #[default] Sound, Env, Lfo, Insert, Sends }   // name(): "Sound", "Env", "LFO", "Insert", "Sends"
pub fn pages_for(track: TrackId) -> &'static [Page];           // synth: all five; drums: Sound, Insert, Sends
pub struct KnobSpec { pub label: &'static str, pub hint: &'static str, pub min: f32, pub max: f32,
                      pub field: fn(&mut TrackParams) -> &mut f32 }
pub fn knob_rows(page: Page, track: TrackId) -> &'static [&'static [KnobSpec]];  // rows of at most 4
pub fn insert_labels(kind: InsertType) -> Option<[(&'static str, &'static str); 3]>;  // (label, hint); None for Off
```

- What each page shows (the spec's page table):
  - **Sound (synth):** the preset combo, then Volume, Filter (−1..=1), Cutoff, Resonance.
  - **Sound (drums):** the kit combo, then Volume, Filter, Tune, Decay.
  - **Env:**
    - Row 1: Attack, Decay, Sustain, Release.
    - Row 2: "Env → Filter" and "Env → Pitch" (both −1..=1).
  - **LFO:**
    - Row 1: the Rate knob (disabled when Sync isn't Off), then the Sync combo, Wave combo and a Free/Note toggle, all built in `tracks.rs`.
    - Row 2: "→ Pitch", "→ Filter", "→ Volume".
  - **Insert:** the Type combo, then A, B, C from `insert_labels` (editing `insert_knobs[kind.index()]`), then Mix. Only the combo shows when the type is Off.
  - **Sends:** Chorus, Delay, Reverb.
- Double-click resets:
  - A knob resets to `*(spec.field)(&mut TrackParams::default())`.
  - Insert knobs reset to `kind.default_knobs()`, and Mix to 1.0.
- The selected page is kept per track in egui temp memory under `Id::new(("page", track.index()))`. It is not saved.
- The octave readout, chord-mode checkbox and Clear button stay below the pages.
- Hints use plain words. For example, Resonance: "Adds a ringing peak at the cutoff. Makes sweeps and wobbles sharper."

- [ ] **Step 1: Write the failing tests** in `pages.rs`:
  - `synth_tracks_have_all_pages`: `pages_for(Lead) == [Sound, Env, Lfo, Insert, Sends]`.
  - `drums_skip_env_and_lfo`: `pages_for(Drums) == [Sound, Insert, Sends]`.
  - `every_knob_has_a_hint`: every `KnobSpec` on every page of every track has a non-empty hint, and so does every `insert_labels` entry. `insert_labels(Off)` is None.
  - `rows_hold_at_most_four_knobs`
  - `defaults_sit_inside_knob_ranges`: for every spec, the default value lies in `min..=max`. `filter`, `env_filter` and `env_pitch` use −1..=1; everything else uses 0..=1.
  - `insert_labels_follow_the_type`: Fuzz gives Drive, Tone, Level; Crush gives Bits, Rate, Low-pass; Chorus gives Rate, Depth, Feedback.

- [ ] **Step 2: Run them to check they fail**

Run: `cargo test --lib ui::pages`
Expected: compile errors.

- [ ] **Step 3: Implement** `pages.rs`, the paged `track_panel`, and `GROOVEBOX_SNAPSHOT_PAGE=sound|env|lfo|insert|sends`. The last one selects that page for the snapshot's track on the first frame.

- [ ] **Step 4: Run them to check they pass, then check the look**

Run: `cargo build --release --all-targets && cargo test`
Expected: all pass, 0 warnings.

Then snapshot each page for track 2 (Lead) and the Insert page for track 4 (Drums), with Insert set to Fuzz via a temporary project if needed:

```bash
GROOVEBOX_SNAPSHOT=$SCRATCH/p.bmp GROOVEBOX_SNAPSHOT_TRACK=2 GROOVEBOX_SNAPSHOT_PAGE=lfo perl -e 'alarm 20; exec @ARGV' ./target/release/groovebox
sips -s format png -Z 1400 $SCRATCH/p.bmp --out $SCRATCH/p.png
```

Expected: the tabs are in order, at most four knobs a row, nothing clipped at the panel's 270 px width, and labels are readable.

- [ ] **Step 5: Commit**

```bash
git add src/ui && git commit -m "feat: Sound, Env, LFO, Insert and Sends pages in the track panel" -m "Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---

### Task 7: Demo renders for listening

**Files:**
- Modify: `examples/render_presets.rs`

**Interfaces:**
- Consumes: `SynthTrack::{set_params, set_tempo, sync_lfo}` and `Insert`.

- [ ] **Step 1: Add four demo renders** to `target/renders/`. Each writes through the existing `write_wav` and uses `play_phrase` with that track's phrase:
  - `demo-saw-lead-lfo-filter-1-8.wav`: Saw Lead, lfo_filter 0.8, Sine, sync Eighth, Free, tempo 110.
  - `demo-acid-bass-fuzz.wav`: Acid Bass through an `Insert` set to Fuzz `[0.7, 0.5, 0.5]`, mix 1.
  - `demo-square-lead-vibrato.wav`: Square Lead, lfo_pitch 0.25, rate knob 0.75 (about 5 Hz), Sync Off.
  - `demo-warm-pad-env-filter.wav`: Warm Pad, env_filter 0.6, attack 0.7.
  - The rendering loop calls `sync_lfo(None)` every 128 samples.

- [ ] **Step 2: Run it**

Run: `cargo run --release --example render_presets && ls target/renders | wc -l`
Expected: exit 0 and 20 files.

- [ ] **Step 3: Commit**

```bash
git add examples && git commit -m "feat: demo renders of the new sound controls" -m "Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```
