# Classic Sounds, Round A — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Punchier leads and classic-gear sounds: three small analog-engine additions (square sub, pulse-width movement, hard sync with an envelope sweep), a retuned Saw Lead, 12 new sounds, and 3 new drum kits.

**Architecture:** The new engine features are fields on `Analog` that default to off in `BASE_ANALOG`, so every existing sound renders bit-for-bit as before. The voice applies them per sample:
- pulse-width movement and the envelope's push on osc 2's pitch are folded into the copied `Analog` before `UnisonBank::render`;
- hard sync lives in `UnisonBank::render`;
- the square sub is in the voice's sub oscillator.

New sounds are entries in `LIBRARY` (in kind order). New kits are appended to `KITS`.

**Tech Stack:** Rust 2024, the existing DSP in `src/audio/dsp` and `src/audio/synth`.

**Spec:** `docs/superpowers/specs/2026-12-19-classic-sounds-design.md`

## Global Constraints

- New engine features default to off. Every existing sound except Saw Lead must render as before. `presets_sound_as_before` passes with no new expected values.
- Saw Lead keeps its name. New kits are appended after Techno. No existing sound or kit is renamed or reordered.
- The audio thread never allocates. Nothing in `render` paths may allocate.
- Names avoid brand names but may use model numbers ("101 Lead", "606").
- Every new sound passes the existing library tests:
  - `every_sound_is_about_as_loud` (±4 dB of the median);
  - `no_sound_has_a_dc_offset`;
  - `pads_supersaws_and_stabs_come_out_wide` (pads);
  - `every_bass_sound_carries_on_laptop_speakers` (basses);
  - `every_sound_is_as_loud_after_other_sounds_have_played`.
- Every new kit passes the existing drum tests:
  - `every_drum_sound_is_audible_and_decays`;
  - `closed_hat_sits_near_the_clap_in_every_kit`;
  - `low_tom_carries_on_laptop_speakers`.
- Recipe numbers in this plan are starting points. Tune gains to pass the loudness test. Any other change of more than about 30% from a listed number gets a ledger ruling.
- Commits end with `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`.

## Review Focus

1. A sync sound at the top of the range (note 108, Shape fully right, envelope sweep on) must stay finite and bounded. Test: `sync_stays_bounded_at_the_top_of_the_range` (Task 2).
2. Sync resets must not produce raw hard edges that alias harshly. Test: `sync_edges_are_smoothed` (Task 2).
3. Pulse-width movement pushed against the edges (width 0.9, depth 0.45) must stay bounded and centred, with no DC offset. Test: `pwm_at_the_edges_stays_bounded_and_centred` (Task 1).
4. On a sync sound, Shape at its centre must leave the sound exactly as designed. Off centre, it must move osc 2's pitch rather than pulse width or mix. Test: `shape_on_a_sync_sound_moves_osc2_pitch` (Task 2).
5. Switching a held note onto or off a sync or PWM sound must not burst in level. Covered by the existing `every_sound_is_as_loud_after_other_sounds_have_played`, which iterates the whole library; run it in Tasks 3 and 4.

---

### Task 1: Square sub and pulse-width movement

**Files:**
- Modify: `src/audio/synth/presets.rs` (`Analog`, `BASE_ANALOG`, a new `Pwm` struct)
- Modify: `src/audio/synth/voice.rs` (`SynthVoice` fields, `start`, the `Engine::Analog` arm of `render`)
- Test: `src/audio/synth/track.rs` (tests module)

**Interfaces:**
- Produces:
  - `pub struct Pwm { pub rate_hz: f32, pub depth: f32 }` (`Clone, Copy, Debug`).
  - `Analog.pwm: Pwm`, default `Pwm { rate_hz: 0.0, depth: 0.0 }`.
  - `Analog.sub_wave: Wave`, default `Wave::Sine`.
  - Both fields are set in `BASE_ANALOG`.

- [ ] **Step 1: Write the failing tests** in `src/audio/synth/track.rs` tests. Add a helper:

```rust
/// One held note of `sound` on Lead, as mono.
fn solo(sound: SynthPreset, pitch: u8, secs: f32) -> Vec<f32> {
    let (l, r) = held_stereo(sound, &[pitch], secs);
    l.iter().zip(&r).map(|(a, b)| 0.5 * (a + b)).collect()
}
/// Share of samples above zero in each 50 ms window.
fn duty_per_window(s: &[f32]) -> Vec<f32> { /* 2_400-sample windows */ }
```

Open filter for all three: `cutoff_hz: 18_000.0`, `filter_env_hz: 0.0`.

```rust
#[test]
fn square_sub_adds_a_square_an_octave_down() {
    let sine_sub = SynthPreset { engine: Engine::Analog(Analog { osc1: Wave::Sine, sub_level: 1.0, ..BASE_ANALOG }), cutoff_hz: 18_000.0, ..BASE };
    let square_sub = SynthPreset { engine: Engine::Analog(Analog { osc1: Wave::Sine, sub_level: 1.0, sub_wave: Wave::Square, ..BASE_ANALOG }), ..sine_sub };
    assert!(brightness(&solo(square_sub, 48, 0.5)) > 1.5 * brightness(&solo(sine_sub, 48, 0.5)));
}

#[test]
fn pwm_moves_the_pulse_width_over_time() {
    let pulse = |depth| SynthPreset { engine: Engine::Analog(Analog { osc1: Wave::Pulse, pwm: Pwm { rate_hz: 2.0, depth }, ..BASE_ANALOG }), cutoff_hz: 18_000.0, ..BASE };
    let spread = |s: Vec<f32>| { let d = duty_per_window(&s[2_400..]); d.iter().cloned().fold(0.0, f32::max) - d.iter().cloned().fold(1.0, f32::min) };
    assert!(spread(solo(pulse(0.3), 60, 1.0)) > 0.3);
    assert!(spread(solo(pulse(0.0), 60, 1.0)) < 0.05);
}

#[test]
fn pwm_at_the_edges_stays_bounded_and_centred() {
    let s = solo(SynthPreset { engine: Engine::Analog(Analog { osc1: Wave::Pulse, pulse_width: 0.9, pwm: Pwm { rate_hz: 6.0, depth: 0.45 }, ..BASE_ANALOG }), cutoff_hz: 18_000.0, ..BASE }, 60, 1.0);
    assert!(s.iter().all(|x| x.is_finite() && x.abs() <= 1.5));
    assert!((s.iter().sum::<f32>() / s.len() as f32).abs() < 0.01);
}
```

Add a fourth test, `pwm_starts_each_note_somewhere_new`:
- play note 60 with `pulse(0.3)` (rate 2 Hz) for 0.2 s;
- `all_off`, render until silent;
- play note 60 again;
- assert that the 50 ms duty right after each start differs by more than 0.05.

- [ ] **Step 2: Run them to see them fail.** Run `cargo test --lib -- square_sub pwm_`. Expected: compile errors, because there's no `sub_wave`, `Pwm` or `pwm` yet.

- [ ] **Step 3: Implement.**
- Add `Pwm`, plus `pwm` and `sub_wave` on `Analog` with the defaults above, in `BASE_ANALOG`.
- The voice's sub oscillator uses `a.sub_wave` instead of `Wave::Sine`.
- The voice gets `pwm_phase: f32`, set in `start` from `fract(age as f32 * 0.618_034)`. Don't draw from `self.noise`: that would shift existing sounds' noise and break the golden test.
- In the `Engine::Analog` arm:
  - when `a.pwm.depth > 0.0`, set `pulse_width = (a.pulse_width + a.pwm.depth * (TAU * pwm_phase).sin()).clamp(0.05, 0.95)` on the copy passed to `bank.render`;
  - advance `pwm_phase` by `a.pwm.rate_hz / sample_rate` (wrapped).
- The Shape knob still sets `pulse_width` first (through `with_shape`), so Shape picks the centre of the swing.

- [ ] **Step 4: Run them to see them pass.** Run `cargo test --lib -- square_sub pwm_ presets_sound_as_before`. Expected: PASS, with the golden test unchanged.

- [ ] **Step 5: Run the full suite, then commit.** Run `cargo test --lib`; expect all pass. Commit with `git commit -m "feat: square sub and pulse-width movement in the analog engine"`.

### Task 2: Hard sync, envelope to osc 2 pitch, Shape on sync sounds

**Files:**
- Modify: `src/audio/synth/presets.rs` (`Analog`, `BASE_ANALOG`, `Engine::shape`, `Engine::with_shape`)
- Modify: `src/audio/synth/analog.rs` (`UnisonBank::render`)
- Modify: `src/audio/dsp/osc.rs` (whatever `Osc` needs to report a wrap and restart mid-sample)
- Modify: `src/audio/synth/voice.rs` (compute the filter envelope before the engine match; fold the osc 2 push into the `Analog` copy)
- Modify: `src/ui/pages.rs` (the Analog Shape hint)
- Test: `src/audio/synth/track.rs`, `src/audio/synth/presets.rs`, `src/ui/pages.rs`

**Interfaces:**
- Consumes: the `solo` helper from Task 1.
- Produces:
  - `Analog.sync: bool`, default `false`.
  - `Analog.osc2_env_semitones: f32`, default `0.0`.
  - `pub(crate) const SYNC_TOP_SEMITONES: f32 = 24.0` in `presets.rs`.
  - On a sync sound, `Engine::shape()` is `osc2_semitones / SYNC_TOP_SEMITONES` and `with_shape(s)` sets `osc2_semitones = s * SYNC_TOP_SEMITONES`. This takes precedence over the pulse and mix cases.

- [ ] **Step 1: Write the failing tests.** In `track.rs` tests, use an open filter; `sync_saws(semitones)` is a sound with `osc1: Saw, osc2: Saw, osc2_semitones: semitones, osc_mix: 1.0, sync: true`:

```rust
#[test]
fn sync_locks_osc2_to_osc1s_period() {
    // Osc 2 alone, a fifth up: synced, it repeats at osc 1's period (note 48 = 130.81 Hz).
    let lag = (SR / 130.813).round() as usize;
    let corr = |s: &[f32]| { /* normalised correlation of s[4_800..14_400] with itself shifted by lag */ };
    assert!(corr(&solo(sync_saws(7.0), 48, 0.5)) > 0.9);
    assert!(corr(&solo(SynthPreset { engine: /* same, sync: false */, ..}, 48, 0.5)) < 0.5);
}

#[test]
fn envelope_raises_osc2_pitch() {
    // A sine on osc 2 only, pushed up an octave by an envelope that falls to 0 within 0.3 s.
    let s = solo(SynthPreset { engine: Engine::Analog(Analog { osc2: Wave::Sine, osc_mix: 1.0, osc2_env_semitones: 12.0, ..BASE_ANALOG }), cutoff_hz: 18_000.0, filter_env: env(0.0, 0.3, 0.0, 0.1), ..BASE }, 60, 0.6);
    assert!(zero_crossings(&s[..1_440]) as f32 > 1.6 * zero_crossings(&s[24_000..25_440]) as f32);
}

#[test]
fn sync_edges_are_smoothed() {
    // A raw restart jumps by up to 2.0 in one sample; smoothed, no step comes close.
    let s = solo(sync_saws(7.0), 72, 1.0);
    let step = s.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max);
    assert!(step < 1.5, "largest step {step}");
}

#[test]
fn sync_stays_bounded_at_the_top_of_the_range() {
    let top = SynthPreset { engine: Engine::Analog(Analog { osc2_semitones: 24.0, osc2_env_semitones: 12.0, ..sync_analog }), ..};
    let s = solo(top, 108, 0.5);
    assert!(s.iter().all(|x| x.is_finite() && x.abs() <= 1.5));
}
```

In `presets.rs` tests:

```rust
#[test]
fn shape_on_a_sync_sound_moves_osc2_pitch() {
    let e = Engine::Analog(Analog { osc1: Wave::Pulse, sync: true, osc2_semitones: 7.0, ..BASE_ANALOG });
    assert!((e.shape() - 7.0 / 24.0).abs() < 1e-6);
    let Engine::Analog(top) = e.with_shape(1.0) else { panic!() };
    assert_eq!((top.osc2_semitones, top.pulse_width), (24.0, 0.5));
    let Engine::Analog(back) = e.with_shape(e.shape()) else { panic!() };
    assert!((back.osc2_semitones - 7.0).abs() < 1e-4);
}
```

In `pages.rs`, extend `engine_labels_follow_the_engine`: the Analog Shape hint contains `"sync"`.

- [ ] **Step 2: Run them to see them fail.** Run `cargo test --lib -- sync envelope_raises shape_on_a_sync engine_labels`. Expected: compile errors, then assertion failures for the hint.

- [ ] **Step 3: Implement.**
- **Fields and Shape.** Add the fields, the constant and the `shape`/`with_shape` cases.
- **The voice.** Compute `env` (the filter envelope) once, before the engine match, instead of after it. This is the same single call per sample, just earlier. In the `Engine::Analog` arm, pass the bank `osc2_semitones + osc2_env_semitones * env`.
- **The bank.** When `a.sync` is on, each copy's osc 2 restarts when that copy's osc 1 wraps. Place the restart at the fraction of the sample where osc 1 wrapped, and smooth the jump in osc 2's value with the same `poly_blep` residual the saw edge uses, applied across the wrap sample and the next. The ratio and top-frequency clamping stay as they are.
- **The hint.** Shape: `"The tone's shape: pulse width on pulse sounds, the synced oscillator's pitch on sync sounds, otherwise the blend of the two oscillators."`

- [ ] **Step 4: Run them to see them pass.** Run `cargo test --lib -- sync envelope_raises shape_on_a_sync engine_labels presets_sound_as_before`. Expected: PASS. If the `< 1.5` step bound proves ill-chosen for a correct BLEP, ledger a ruling with the measured value.

- [ ] **Step 5: Run the full suite, then commit.** Run `cargo test --lib`. Commit with `git commit -m "feat: hard sync with an envelope sweep in the analog engine"`.

### Task 3: Punchy leads

**Files:**
- Modify: `src/audio/synth/presets.rs` (`LIBRARY` Lead section; the `library_holds_…` name-list test)
- Test: `src/audio/synth/track.rs` (`punchy_leads_snap_open`)

**Interfaces:**
- Consumes: `Pwm`, `sub_wave` (Task 1); `sync`, `osc2_env_semitones` (Task 2).
- Produces: Lead sounds in this order after Soft Sine's group. Final order: Saw Lead, Square Lead, Soft Sine, Acid Lead, Supersaw Lead, PWM Lead, Mini Lead, Sync Lead, Hoover Lead, 101 Lead, G-Funk Lead, Brass Lead, Trap Lead.

- [ ] **Step 1: Write the failing test** in `track.rs`. Measured on 2026-12-19: today's Saw Lead scores 1.02, and the punchy Saw Lead recipe below scores 1.44.

```rust
#[test]
fn punchy_leads_snap_open() {
    // Brighter in the first 50 ms than at 400 ms: the filter snaps open, then falls back.
    for name in ["Saw Lead", "Mini Lead", "101 Lead", "G-Funk Lead", "Trap Lead"] {
        let mut tr = SynthTrack::new(Lead, SR);
        tr.set_preset(index_of(Lead, name));
        assert_eq!(library()[index_of(Lead, name)].name, name, "{name} is missing");
        tr.note_on(72, 0.8);
        let s = render(&mut tr, 0.5);
        let snap = brightness(&s[..2_400]) / brightness(&s[19_200..21_600]);
        assert!(snap >= 1.3, "{name} snaps by only {snap:.2}");
    }
}
```

Update `library_holds_the_round_one_sounds_by_kind`: rename it to `library_holds_every_sound_by_kind`, with the seven new leads inserted after `"PWM Lead"`.

- [ ] **Step 2: Run it to see it fail.** Run `cargo test --lib -- punchy_leads library_holds`. Expected: FAIL with "Saw Lead snaps by only 1.02" and the name-list mismatch.

- [ ] **Step 3: Add the sounds.** `env(a, d, s, r)` is the existing helper; all are `kind: Kind::Lead`, `..BASE`; `Lp24` means `filter_type: FilterType::Lp24`. A comment above each new sound names its inspiration in one line.

| Name | Engine (`..BASE_ANALOG`) | Filter | Filter env (`filter_env_hz`, `filter_env`) | Amp env | Other |
| --- | --- | --- | --- | --- | --- |
| Saw Lead (retune) | Saw + Saw, detune 7 c, mix 0.5, unison 3, unison detune 10 c, width 0.4 | Lp24, 900 Hz, res 1.5 | 3 500, env(0.005, 0.3, 0.25, 0.2) | env(0.003, 0.2, 0.8, 0.15) | drive 0.3, glide 0.05 |
| Mini Lead | Saw + Saw −12 st, detune 5 c, mix 0.4 | Lp24, 700 Hz, res 2.0 | 3 000, env(0.005, 0.25, 0.3, 0.2) | env(0.003, 0.2, 0.85, 0.15) | drive 0.35, glide 0.06 |
| Sync Lead | Saw + Saw +7 st, sync, osc2_env 12 st, mix 0.7, unison 2, unison detune 6 c, width 0.3 | Lp24, 2 500 Hz, res 1.0 | 2 000, env(0.01, 0.5, 0.3, 0.3) | env(0.005, 0.2, 0.85, 0.2) | drive 0.2, glide 0.03 |
| Hoover Lead | Pulse + Saw, mix 0.4, pwm (5 Hz, 0.35), unison 7, unison detune 18 c, width 1.0 | Lp24, 2 500 Hz, res 0.8 | 1 500, env(0.01, 0.2, 0.6, 0.15) | env(0.005, 0.2, 1.0, 0.1) | drive 0.35, pitch drop 12 st over 0.12 s, glide 0.05 |
| 101 Lead | Square + Square, mix 0, sub 0.5 square | Lp24, 1 000 Hz, res 2.5 | 3 000, env(0.003, 0.2, 0.2, 0.15) | env(0.003, 0.15, 0.8, 0.12) | drive 0.3, glide 0.03 |
| G-Funk Lead | Saw only (mix 0) | Lp24, 500 Hz, res 3.5 | 3 000, env(0.005, 0.12, 0.2, 0.1) | env(0.002, 0.2, 0.9, 0.12) | drive 0.4, glide 0.12 |
| Brass Lead | Saw + Pulse (width 0.4), detune 6 c, mix 0.5, unison 3, unison detune 8 c, width 0.4 | Lp24, 1 000 Hz, res 0.9 | 2 500, env(0.05, 0.6, 0.5, 0.4) | env(0.02, 0.3, 0.85, 0.3) | drive 0.15, glide 0.03 |
| Trap Lead | Saw + Saw, detune 9 c, mix 0.5, unison 5, unison detune 14 c, width 0.7 | Lp24, 600 Hz, res 1.8 | 4 500, env(0.001, 0.15, 0.0, 0.1) | env(0.002, 0.25, 0.6, 0.12) | drive 0.5, pitch drop 5 st over 0.05 s, glide 0.03 |

Set each `gain` so `every_sound_is_about_as_loud` passes. Run `cargo run --release --example render_presets` and aim each new lead within ±1.5 dB of the median.

- [ ] **Step 4: Run the tests to see them pass.** Run `cargo test --lib -- punchy_leads library_holds every_sound named_features no_sound`. Expected: PASS.

- [ ] **Step 5: Run the full suite, then commit.** Run `cargo test --lib`. Commit with `git commit -m "feat: punchier Saw Lead and seven classic leads"`.

### Task 4: Bass, pads, keys and stab

**Files:**
- Modify: `src/audio/synth/presets.rs` (`LIBRARY`, the name-list test)

**Interfaces:**
- Consumes: Tasks 1–2's fields.
- Produces, in kind order:
  - "101 Bass", after "808 Bass";
  - "House Piano", after "Bell Keys";
  - "PWM Strings" and "Dusty Pad", after "Glass Pad";
  - "Sync Stab", after "Brass Stab".

- [ ] **Step 1: Update the failing test.** Add the five names to `library_holds_every_sound_by_kind`, making 42 in all. Add to `named_features_are_present`:
  - "101 Bass" has `sub_wave == Wave::Square`;
  - "PWM Strings" has `pwm.depth > 0.0`;
  - "Sync Stab" has `sync`;
  - "House Piano" uses the FM engine.

- [ ] **Step 2: Run it to see it fail.** Run `cargo test --lib -- library_holds named_features`. Expected: FAIL (the names are missing).

- [ ] **Step 3: Add the sounds.**

| Name | Kind | Engine | Filter / envs | Other |
| --- | --- | --- | --- | --- |
| 101 Bass | Bass | Saw only, sub 0.7 square | Lp24, 300 Hz, res 2.0; filter env 2 500, env(0.001, 0.18, 0.0, 0.1); amp env(0.002, 0.3, 0.8, 0.1) | drive 0.2 |
| House Piano | Keys | FM, algorithm 5, ratios [1.0, 1.0, 4.0], levels [1.0, 0.8, 0.6], amount 2.2, decay 0.35, feedback 0.1, stereo detune 3 c | cutoff 9 000; amp env(0.001, 1.2, 0.2, 0.35) | M1-style bright piano (est.) |
| PWM Strings | Pad | Pulse + Pulse, detune 6 c, mix 0.5, pwm (0.8 Hz, 0.3), unison 3, unison detune 12 c, width 0.8 | Lp12, 3 500 Hz; amp env(0.3, 0.5, 0.9, 0.8) | — |
| Dusty Pad | Pad | Saw + Saw, detune 12 c, mix 0.5, unison 3, unison detune 15 c, width 0.7, noise 0.05 | Lp12, 900 Hz; amp env(0.4, 0.6, 0.8, 1.0) | drive 0.25 |
| Sync Stab | Stab | Saw + Saw +10 st, sync, osc2_env 14 st, mix 0.7, unison 3, unison detune 10 c, width 0.6 | Lp24, 1 800 Hz, res 1.0; filter env 4 000, env(0.001, 0.15, 0.0, 0.15); amp env(0.002, 0.3, 0.0, 0.2) | drive 0.25 |

Gains as in Task 3.

- [ ] **Step 4: Run the tests to see them pass.** Run `cargo test --lib`. Expected: all pass, including:
  - `every_sound_is_about_as_loud` and `no_sound_has_a_dc_offset`;
  - `pads_supersaws_and_stabs_come_out_wide`;
  - `every_bass_sound_carries_on_laptop_speakers`;
  - `every_sound_is_as_loud_after_other_sounds_have_played`.

Run `cargo run --release --example render_presets`: no sound beyond ±3 dB, and every new sound's peak below 1.0.

- [ ] **Step 5: Commit** with `git commit -m "feat: 101 Bass, House Piano, PWM Strings, Dusty Pad and Sync Stab"`.

### Task 5: Three drum kits and the README

**Files:**
- Modify: `src/audio/drums/kits.rs` (`KITS`, after Techno)
- Modify: `README.md` (line 46's counts)
- Test: `src/audio/drums/kits.rs` or `src/audio/drums/track.rs` tests

**Interfaces:**
- Produces: kits 7, 8 and 9, named "606", "CR-78" and "Boom Bap".

- [ ] **Step 1: Write the failing test** `kits_end_with_the_classic_machines`. It asserts that `kits().iter().map(|k| k.name)` equals `["808", "Tight", "Lo-fi", "909", "House", "Trap", "Techno", "606", "CR-78", "Boom Bap"]`.

- [ ] **Step 2: Run it to see it fail.** Run `cargo test --lib -- kits_end_with`. Expected: FAIL.

- [ ] **Step 3: Add the kits.** Each drum is `s(tune_hz, decay, tone, noise, drive)`, in the order kick, snare, clap, closed hat, open hat, low tom, high tom, cowbell.

| Kit | Kick | Snare | Clap | Closed hat | Open hat | Low tom | High tom | Cowbell | Crush |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 606 | (55, 0.35, 1.2, 0.3, 0.3) | (190, 0.15, 0.35, 0.6, 0.0) | (1 100, 0.2, 0, 0, 0) | (9 000, 0.09, 0, 0, 0) | (9 500, 0.3, 0, 0, 0) | (100, 0.25, 1.0, 0, 0.3) | (160, 0.2, 0.6, 0, 0) | (800, 0.15, 0, 0, 0) | 0.0 |
| CR-78 | (60, 0.25, 0.4, 0.1, 0.0) | (220, 0.12, 0.6, 0.3, 0.0) | (1 000, 0.15, 0, 0, 0) | (10 000, 0.1, 0, 0, 0) | (10 000, 0.35, 0, 0, 0) | (110, 0.3, 0.9, 0, 0.3) | (170, 0.25, 0.5, 0, 0) | (700, 0.12, 0, 0, 0) | 0.0 |
| Boom Bap | (52, 0.35, 0.8, 0.25, 0.5) | (200, 0.2, 0.25, 0.8, 0.3) | (1 000, 0.2, 0, 0, 0.2) | (7 000, 0.1, 0, 0, 0) | (7 500, 0.3, 0, 0, 0) | (95, 0.3, 0.9, 0, 0.4) | (150, 0.25, 0.6, 0, 0.2) | (650, 0.15, 0, 0, 0) | 0.45 |

Add a one-line comment above each kit describing its character. Tune closed-hat decays and low-tom tone and drive only as far as the existing kit tests need.

- [ ] **Step 4: Update the README** from "30 sounds, or 7 drum kits" to "42 sounds, or 10 drum kits".

- [ ] **Step 5: Run the tests to see them pass.** Run `cargo test --lib`. Expected: all pass, including:
  - `every_drum_sound_is_audible_and_decays`;
  - `closed_hat_sits_near_the_clap_in_every_kit`;
  - `low_tom_carries_on_laptop_speakers`;
  - `kits_end_with_the_classic_machines`.

Run `cargo build --release --all-targets`: no warnings. Run `cargo run --release --example render_presets`: it renders the new kits.

- [ ] **Step 6: Commit** with `git commit -m "feat: 606, CR-78 and Boom Bap drum kits"`.
