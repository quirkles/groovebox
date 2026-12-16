# Groovebox prototype: design

Date: 2026-12-16
Status: approved by Alex, 2026-12-16

## Why this exists

Alex is thinking about buying an M-VAVE FM-1 running SLOOP, a free custom
firmware that turns the FM-1 into a four-track live groovebox
(<https://github.com/isod89/sloop-fm1>). Before spending money on a device that
might never get used, Alex wants a laptop prototype that feels like SLOOP, to
find out whether this way of making music is enjoyable.

The priority is **making tunes**: it has to be playable and sound decent.
Being able to read the code out of curiosity is a nice extra, not a goal.
Alex knows Rust and expects Claude to write most of the code.

**Success:** after a weekend of playing with it, Alex knows whether the SLOOP
workflow is for them. In practice, Alex can build a 4-bar loop with drums,
bass, chords and lead in 10 to 15 minutes, it sounds good enough to enjoy,
and playing feels immediate.

## Goals

1. Four tracks: **Chords**, **Lead**, **Bass** (synth tracks) and **Drums**.
2. A handful of presets per track (4 to 6 each), picked from a list.
3. **Live recording is the main way to make music**, as on SLOOP: a loop
   plays, you arm record and play along, and each pass layers on top.
4. **Grids are the second way:** a step grid for drums, and a simple note
   grid for fixing or adding notes on the synth tracks.
5. Knobs per track for volume, filter, reverb and delay.
6. Tempo, swing, and a key/scale setting.
7. Save and load a project.
8. The laptop keyboard is the instrument.

## Non-goals (for this prototype)

- Song mode, sections, chaining, or multiple patterns per track.
- Samples or sample import. All sounds are synthesized.
- MIDI input, output or clock sync.
- Arpeggiator.
- Deep sound editing. Presets plus a few knobs, not a full synth editor.
- Recording knob movements (automation).
- Exporting audio.
- Windows or Linux support. It only needs to run on Alex's Mac.

These are candidates for later if the prototype gets used.

## Anti-goals (what would make it a failure even if it works)

- **It stops feeling like SLOOP.** If it turns into a mini DAW with a
  timeline and piano roll as the main interface, it can't answer the
  question. Playing live into a loop must stay the centre.
- **Sloppy timing or noticeable key lag.** Notes must land on the beat while
  Alex is clicking around, and key presses must sound immediately.
  Responsiveness is part of what Alex likes about SLOOP.
- **Sounding bad.** Harsh presets, clipping when four tracks play at once,
  or thin drums would make Alex blame the workflow for what is really a
  sound problem.
- **Taking weeks before the first tune.** Get to "play keys over a looping
  drum beat" early, then add the rest.

## Constraints

- Rust desktop app on macOS (Apple laptop, built-in speakers or headphones).
- Input is the laptop keyboard for notes, plus trackpad or mouse for knobs,
  buttons and grids. No MIDI keyboard.
- Timing has to stay tight however busy the UI is.
- **Key-to-sound latency: under 20 ms** from key press to sound, with
  about 10 ms as the aim. Measure it early, before building much on top.
  *(Claude's call: around 20 ms is where playing starts to feel laggy.)*
- No stuck notes. A note whose key was released, or whose key was held when
  the window lost focus, must stop.

## Approaches considered

| Approach | Trade-offs | Decision |
|---|---|---|
| **A. Rust desktop app**: egui (via eframe) for the UI, fundsp for sound building blocks, native audio output | Alex's preferred language, so the code is readable. Native audio gives the shortest key-to-sound delay. egui handles knobs, buttons and grids well. More to build: presets and drum sounds are made from scratch, and it looks plain unless time goes into looks. | **Chosen by Alex** |
| B. Browser app: TypeScript + Tone.js | Fastest to something that sounds good (ready-made synths, drums, reverb, delay, beat clock) and easy to make look nice. Not Rust, and key-to-sound delay is a bit higher. | Not chosen |
| C. Terminal app (e.g. ratatui) | Most terminals report key presses but not key releases, so you can't hold a chord or a long note. Knobs are awkward as text. | Ruled out |
| D. Hybrid (Rust audio + web UI, e.g. Tauri) | Two languages and a bridge between them: too many moving parts for a prototype. | Ruled out |

fundsp is the intended source of DSP building blocks (oscillators, filters,
reverb, delay). Where fundsp is awkward, for example per-voice control,
plain Rust DSP is fine.

## What it does

### Tracks and sounds

| Track | Voices | Preset ideas (builder's call on final list) |
|---|---|---|
| Chords | Polyphonic, ~8 voices | Warm pad, electric piano (FM), pluck, organ, strings |
| Lead | Mono, last-note priority, glide set per preset | Saw lead, square lead, soft sine, acid |
| Bass | Mono, last-note priority, glide set per preset | Sub bass, saw/acid bass, pluck bass, FM bass |
| Drums | One voice per drum sound | 2 or 3 kits, e.g. 808-style, tight, lo-fi |

The drum kit has 8 sounds: kick, snare, clap, closed hat, open hat, low tom,
high tom or perc, and rim or cowbell. *(Claude's call.)*

Synth presets can share one voice design (for example two oscillators, a
filter with its own envelope, and an amp envelope, with an FM option) and
differ only in settings. That is the builder's call.

### Playing on the laptop keyboard

Layout agreed with Alex, matching Ableton's computer keyboard:

```
 W E   T Y U   O P        <- sharps: C# D#  F# G# A#  C# D#
A S D F G H J K L ;       <- C D E F G A B C D E
```

- Z and X shift down or up an octave.
- On the Drums track the white keys A to K play the 8 drum sounds.
- Laptop keys have no velocity, so notes play at a fixed velocity.
  *(Claude's call.)*
- Key repeat from holding a key is ignored.

Other keys *(Claude's call; builder can adjust if something clashes)*:

- **1 to 4:** select track.
- **Shift + 1 to 4:** mute or unmute a track.
- **Space:** play or stop.
- **Enter:** arm or disarm recording.
- **Cmd+Z / Cmd+Shift+Z:** undo / redo (see below).
- **Cmd+S / Cmd+O:** save / open.

No text fields may steal keyboard focus during normal playing.

### Key, scale and chord mode

- Key (root note) and scale: off (chromatic), major, minor, dorian, major
  pentatonic, minor pentatonic, blues.
- **When a scale is set, out-of-scale notes snap to the nearest note in the
  scale**, so the piano layout keeps its meaning but wrong notes can't
  happen. *(Claude's call.)*
- The scale only filters what you play. **Changing the key or scale never
  changes notes already recorded.** Recorded notes that fall outside the
  current scale still play, and the note grid shows them as out of scale.
  *(Claude's call: silently rewriting a recorded tune would be worse.)*
- **Chord mode** on the Chords track: when on, each key plays a full triad
  built from the current scale (or a major triad when the scale is off).
  When off, you play the notes yourself. Pressing 3 keys at once works on
  most laptop keyboards, but one key per chord is much easier to play.
  *(Claude's call.)*

### The loop, recording and overdubbing

- One loop length for the whole project: **1, 2 or 4 bars** of 4/4, as on
  SLOOP. Every track loops at that length.
- When record is armed and the loop is playing, notes played on the
  selected track are recorded into it. Each pass adds to what is there.
- If record is armed while stopped, pressing play starts with a **1-bar
  count-in**. *(Claude's call.)*
- **Metronome** click, toggleable, so you can record before there are drums.
- **Quantize** recorded notes to 1/16 by default, with a toggle to keep
  exact timing (SLOOP has the same switch). So the stored timing needs finer
  resolution than 1/16.
- **Undo (Cmd+Z) steps back through one shared history of note changes**
  across all tracks, and Cmd+Shift+Z redoes. Each loop cycle that recorded
  at least one note is one step, so a bad note late in a long take doesn't
  cost the whole take. Each grid edit is also one step. If record is armed
  mid-loop, recording starts right away and that partial cycle is its own
  step. **Clear** empties the selected track and can be undone too.
  *(Claude's call: overdubbing without undo is frustrating.)*
- Drums can be recorded live like any track, and the hits show up on the
  drum grid.

Builder's call: what happens to a note held across the loop end, and what
lengthening or shortening the loop does to existing notes (repeating the
existing loop to fill a longer one is the usual groovebox behaviour).

### Grids

- **Drum grid:** 8 rows (one per drum sound) by 16 steps per bar, with a
  moving playhead. Clicking a cell cycles off → on → accent → off.
  *(Accent: Claude's call, since laptop keys have no velocity.)* For 2- and
  4-bar loops, show all steps or page through bars: builder's call.
- **Note grid** for synth tracks: pitch rows (scale notes highlighted when a
  scale is set) by 1/16 columns. It must let you add, delete and move notes
  and change their length. Notes recorded live show up here.

Both grids edit the same note data that live recording writes. They are
views of one pattern per track, not separate patterns.

### Knobs and effects

Per track, always visible:

- **Volume**
- **Filter:** one knob, centre is off, left sweeps a low-pass, right sweeps a
  high-pass (as SLOOP's FILT knob does).
- **Reverb send**
- **Delay send**

Per synth track, also: **Attack** and **Release**. Per drum track: **Decay**
(and Tune if it's cheap). *(Claude's call.)*

Global:

- Tempo (roughly 60 to 200 BPM) and swing.
- One shared reverb and one shared delay. The delay is synced to tempo
  (1/8, dotted 1/8 or 1/4), with a feedback knob.
- Master volume, with a limiter or soft clip so four tracks together don't
  distort.

Knobs are dragged with the trackpad or mouse. Knob moves are live only and
not recorded.

### Save and load

One project per file: tempo, swing, key, scale, loop length, and per track
the preset, knob values, mute state and notes. Format and location:
builder's call.

## Left to the builder

- Crate choices beyond egui/eframe and fundsp (audio output, file dialogs,
  serialization) and their versions.
- How the UI thread and audio thread talk, and where the sequencer clock
  lives. The constraints above (tight timing, no stuck notes, immediate
  key response) are the bar.
- Meeting the latency target. If egui's frame loop pushes key-to-sound
  past it, take key events before egui does (for example from the window
  events directly) rather than changing the UI stack.
- Timing resolution, data model and file format.
- Screen layout and look, within one rule: the selected track's knobs, the
  transport, and the current grid should be visible together without
  switching screens.
- Final preset list and sound design.
- Build order, as long as playing keys over a looping beat comes early.
- Testing approach.

## Prior art

- SLOOP for the M-VAVE FM-1: the model for workflow and track layout.
  Three synth tracks plus drums, live loop recording with overdub, a step
  grid and a notes editor, four knobs per layer, per-track filter and
  reverb/delay sends, key/scale, swing, and quantize on or off.
- Ableton Live's computer keyboard mode: the key layout.
