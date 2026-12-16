# Groovebox: SLOOP-style sound shaping — design

Status: draft for Alex's review, 2026-12-16.
Builds on: `2026-12-16-groovebox-design.md` (the prototype, Tasks 1–17 built on branch `prototype`).

## Intent

Alex tried the prototype, liked it, and wants to shape the sounds more: "modulate the sounds a bit more, add distortion etc". He calls himself a novice and asked for two things: stick to the standard meaning of synth terms, and take the features from SLOOP (the FM-1 firmware he is thinking of buying) or similar FM-1 firmware.

The prototype exists to answer one question: would Alex enjoy the FM-1 with SLOOP? So sound shaping should look and behave like SLOOP's. That makes the prototype more faithful to the FM-1, and it teaches Alex where things live on the hardware.

This replaces one line of the original design. Its non-goal "deep sound editing" is dropped for the controls below, because SLOOP itself has them.

## What SLOOP does (the model)

From SLOOP's manual (SLOOP.md and GUIDE.md, version 2.8.5, github.com/isod89/sloop-fm1). Each track has:
- **Pages of four knobs:** ENV, ENV DEST, LFO, LFO 2, LFO DEST, FX, FILTER, DLY, REV/CHO.
- **One envelope (ADSR):** shapes the volume. ENV DEST sends the same envelope to the filter and to pitch, each by a ± amount.
- **One LFO:**
  - Rate in Hz, or synced to the beat (OFF, 4 bars, 2 bars, 1 bar, 1/2, 1/4, 1/8, 1/8T, 1/16, 1/16T, 1/32).
  - Wave: sine, triangle, saw, square, sample-and-hold.
  - Trigger: NOTE (restarts with each new phrase) or FREE.
  - LFO DEST sends it to pitch (vibrato), filter, and volume (tremolo).
- **An insert effect:** OFF, SOFT, HARD, FOLD, FUZZ, CRUSH, PHASR, FLANG or CHOR. Three type-dependent knobs (A, B, C) and a MIX knob:
  - The distortions: A = drive, B = tone, C = level.
  - CRUSH: A = bits (1–16), B = rate (689 Hz–44 kHz), C = low-pass.
  - Phaser, flanger, chorus: A = rate, B = depth, C = feedback.
- **Sends:** chorus, delay and reverb, plus a drive send. The drive send is not taken here; the insert covers distortion.

## Goals

1. Every synth track (Chords, Lead, Bass) gets SLOOP's envelope, envelope routing, LFO, LFO routing and insert effect, plus Cutoff and Resonance for the synth's own filter.
2. The Drums track gets the insert effect and the chorus send.
3. Every track gets a chorus send, next to the existing delay and reverb sends.
4. Controls are grouped on tabbed pages of at most four knobs per row, named and ordered like SLOOP's pages.
5. Every knob has a plain-words hover hint (e.g. Resonance: "Adds a ringing peak at the cutoff. Makes sweeps and wobbles sharper.").
6. With every new control at its default, every preset and every saved `.groove` file sounds exactly as it does today.

## Non-goals

- SLOOP's 27 punch-in effects, the master Dust, Duck and Filter, and texture beds. A possible later round (approach C).
- Parameter locks per step, automation, arpeggiator, song sections.
- More than one LFO per track, a free modulation matrix, or destinations beyond SLOOP's fixed ones. SLOOP's SHP (shape) destination is not taken: these voices have no shape parameter.
- LFO phase and fade-in (SLOOP's PHS and FADE), and envelope note-value sync (ESYNC).
- Editing oscillators or FM operators.
- Selecting and copying notes. That is Alex's next request, designed separately.

## Anti-goals (failure even if it works)

- Turning the track panel into a DAW-style synth editor. Four knobs a row, a few tabs, nothing deeper.
- Changing how existing presets or saved files sound by default.
- Clicks or zipper noise when a knob moves, or when the insert type changes while playing.
- Breaking the audio-thread rules: no allocation, freeing, locking or blocking on the audio thread. Output stays finite and within ±1.0 with every control at its maximum.
- Noticeably more CPU: no stutter with all four tracks busy on Alex's MacBook Pro.

## Approaches considered

- **A. SLOOP's core sound controls (chosen by Alex).** Envelope, envelope routing, LFO, LFO routing, insert effect, Cutoff, Resonance and sends, on SLOOP-like pages. The most faithful to the FM-1.
- **B. Just the essentials.** A Drive knob, Resonance, and one LFO on the filter. Quick, but little like SLOOP, so it teaches less about the FM-1.
- **C. A plus SLOOP's performance layer.** Adds the punch-in effects (held on keys, which needs a modifier because letter keys play notes) and master Dust and Duck. Deferred until A feels right.

## The design

### Pages (track panel)

The track list and mute buttons stay at the top of the panel. Below them, a row of tabs picks the page. Pages and their contents:

| Page | Synth tracks | Drums |
|---|---|---|
| **Sound** | preset combo; Volume, Filter, Cutoff, Resonance | kit combo; Volume, Filter, Tune, Decay |
| **Env** | Attack, Decay, Sustain, Release; second row: Env → Filter, Env → Pitch | (no tab) |
| **LFO** | Rate, Sync (combo), Wave (combo), Trigger (Note/Free toggle); second row: → Pitch, → Filter, → Volume | (no tab) |
| **Insert** | Type (combo); A, B, C, Mix (labels follow the type) | same |
| **Sends** | Chorus, Delay, Reverb | same |

The octave readout, chord-mode checkbox and Clear button stay below the pages, as now. The selected tab is remembered per track for the session; it is not saved.

### What each control does

All knobs keep the existing behaviour: drag vertically, double-click to reset.

**Centred knobs** (Cutoff, Resonance, Attack, Decay, Sustain, Release):
- Stored as 0–1 knob positions, like today's Attack and Release. 0.5 means "the preset's own value".
- The mapping is relative to the current preset, so changing preset keeps the knob positions and applies the same offset to the new preset, as Attack and Release already do. (Builder-check call.)
- Sustain and Resonance map piecewise:
  - The left half runs from the minimum up to the preset's value.
  - The right half runs from the preset's value up to the maximum.
  - If a preset is already at an end, that half of the knob does nothing.

**Sound (synth):**
- **Volume, Filter:** unchanged. Filter is SLOOP's one-knob track filter: low-pass left, high-pass right, centre off.
- **Cutoff:** the synth's own low-pass filter, per voice. The centre is the preset's cutoff. Each side reaches 3 octaves away.
- **Resonance:** the same filter's Q. The centre is the preset's resonance; the left end is flat (0.7); the right end is strongly ringing but stable, with the Q capped by the builder so output stays bounded.

**Env (synth):** one envelope per track, applied to every voice.
- **Attack, Decay, Release:** the centre is the preset's time, and the range runs ×0.25 to ×4 (the existing `knob_scale`).
- **Sustain:** the centre is the preset's level; left reaches 0, right reaches full.
- **Env → Filter:** bipolar, centre 0. Moves Cutoff by up to ±4 octaves at the envelope's peak.
- **Env → Pitch:** bipolar, centre 0. Bends pitch by up to ±12 semitones at the envelope's peak.
- Each preset's built-in filter envelope stays as part of its character, is not shown, and still applies.

**LFO (synth):** one LFO per track, shared by its voices.
- **Rate:** 0.1–20 Hz, exponential. Ignored when Sync is not Off.
- **Sync:** Off, 4 bars, 2 bars, 1 bar, 1/2, 1/4, 1/8, 1/8T, 1/16, 1/16T, 1/32 (SLOOP's list).
- **Wave:** Sine, Triangle, Saw, Square, S&H (a new random value each cycle).
- **Trigger:**
  - **Free:**
    - Synced, while playing: the phase comes from the playhead, so the wobble lands on the same beat every loop.
    - Synced, while stopped: it keeps running at the synced rate from where it was. Notes played while stopped still wobble.
    - On Play, it rejoins the playhead; smoothing hides the jump.
    - Unsynced: it just runs.
    - (Builder-check call.)
  - **Note:** the LFO restarts when a note starts while no other note is held on the track.
- **→ Pitch:** 0 to ±2 semitones (vibrato).
- **→ Filter:** 0 to ±3 octaves of Cutoff.
- **→ Volume:** 0–100 % tremolo.

**Insert (all tracks):** one effect on the track's signal, before the track filter.
- **Type:** Off, Soft, Hard, Fold, Fuzz, Crush, Phaser, Flanger, Chorus.
- **Soft, Hard, Fold, Fuzz:** A = Drive, B = Tone (dark to bright), C = Level.
  - Soft is smooth saturation; Hard clips.
  - Fold is a wavefolder; Fuzz is high-gain asymmetric clipping.
  - Level is set so the centre is about as loud as the dry sound.
- **Crush:** A = Bits (16 down to 1), B = Rate (44.1 kHz down to 689 Hz, sample-and-hold), C = Low-pass after the crush.
- **Phaser, Flanger, Chorus:** A = Rate, B = Depth, C = Feedback.
- **Each type remembers its own A, B and C.** Going Fuzz → Crush → Fuzz brings back your Fuzz settings, and a knob never changes meaning under a value set for another type. Each type's defaults are chosen by the builder so the effect is clearly audible as soon as it's picked. (Builder-check call.)
- **Mix:** dry to wet, shared across types. Defaults to fully wet, so picking a type is immediately audible. The insert defaults to Off, so this changes nothing until a type is picked.
- Type Off bypasses the effect entirely.
- Inserts are mono, like the tracks today. Stereo width comes from the chorus send, delay and reverb. This keeps the voice and track code mono and the CPU cost low. (Builder-check call.)

**Sends (all tracks):**
- **Chorus:** new send to a global stereo chorus. Fixed rate and depth chosen by the builder; no global chorus knobs this round.
- **Delay, Reverb:** unchanged.

### Signal path per track

voices (with per-voice filter, envelope routing and LFO) → insert → track filter → volume → dry mix, plus chorus, delay and reverb sends.

The global chorus output joins the mix next to delay and reverb. It does not feed the reverb.

### Data and files

- `TrackParams` gains fields for every new control.
  - Enums: LFO sync, LFO wave, LFO trigger, insert type.
  - `f32`s: Cutoff, Resonance, Sustain, the two Env amounts, Rate, the three LFO amounts, Mix, Chorus send.
  - A, B, C for every insert type: a fixed-size table, one row per type.
  - The existing `decay` field doubles as the synth envelope's Decay (centre = as designed), so drums and synths share it.
- Defaults reproduce today's sound:
  - Every amount and send is 0, and the insert is Off.
  - Cutoff, Resonance, Attack, Decay, Sustain and Release sit at their centre.
- `TrackParams` stays `Copy`, so the existing `SetTrackParams` command carries it unchanged.
- Old `.groove` files load: `TrackParams` already falls back to defaults for missing fields. `sanitize` clamps every new field, and unknown enum strings fall back to their default.

### Engine

- The audio-thread rules from the original design hold. Insert delay lines (flanger, chorus, phaser) and the global chorus buffer are allocated in `Engine::new`, sized for their maximum delay.
- Parameters that change sound continuously are smoothed on the audio thread so knob moves don't click: Cutoff, Resonance, drive, mix, sends and volume. Changing the insert type crossfades over a few milliseconds.
- The LFO's output is slewed too (it can't cross its range in under 2 ms), so square, saw and sample-and-hold jumps, Note restarts and re-syncing on Play don't click. (Added after the final review.)
- Synced LFOs read the transport position and tempo the engine already has (behaviour when stopped is under Trigger above).

### Testing

Each of these gets a unit test, in the style of the existing suite:
- Every insert type, at extreme settings, is finite and bounded. Mix 0 equals dry, and Type Off is bit-identical to dry.
- Drive raises harmonic content. Crush at 1 bit produces two levels.
- A synced LFO's period matches the tempo; Note trigger restarts it; Free + Sync keeps phase locked to the playhead while playing and keeps running while stopped.
- Switching insert type and back restores that type's A, B, C.
- Changing preset keeps the centred knobs' positions.
- Env → Filter and LFO → Filter change brightness; Env → Pitch bends pitch.
- With all-default params, every preset renders sample-identical to the current renderer: the "sounds the same" guarantee.
- An old file without the new fields loads with defaults; new fields round-trip; out-of-range values are clamped.
- The engine's `output_never_exceeds_full_scale` test is extended with every new control at maximum on every track.

The render example gains a few demo files (e.g. Saw Lead with LFO → Filter synced to 1/8, and Bass through Fuzz) for Alex's ears.

## Left to the builder

- Exact DSP for each insert (curve shapes, phaser stage count, flanger and chorus delay ranges) within the ranges above.
- The fixed global chorus settings, and smoothing times.
- The exact Resonance cap, chosen against the bounded-output tests.
- Hover-hint wording, in plain words.
