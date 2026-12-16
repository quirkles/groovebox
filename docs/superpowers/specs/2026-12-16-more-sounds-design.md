# Groovebox: more and better sounds — design

Status: draft for Alex's review, 2026-12-16.
Builds on: `2026-12-16-groovebox-design.md` (the prototype) and `2026-12-16-sound-shaping-design.md` (the Sound/Env/LFO/Insert/Sends pages).

## Intent

Alex likes the groovebox but finds it limited: "not a massive fan of the sounds, they all sound a bit flat and a little similar". He asked for more presets, and to take inspiration from SLOOP, JamesOS and the other well-reviewed FM-1 firmwares, as before. He is a novice: terms keep their standard meaning.

The groovebox exists to answer one question: would Alex enjoy an FM-1 running SLOOP? A sound set that is flat and samey gives a false "no", so the sounds have to be good enough not to be the thing he is judging.

Why they sound flat and similar today:
- **One recipe.** Every synth sound except two is two basic oscillators through one low-pass filter. Five of the 13 (Warm Pad, Strings, Saw Lead, Acid Lead, Acid Bass) are two saw waves through a low-pass, differing only in settings.
- **Mono.** Each note is a single mono signal; the only width comes from the shared chorus and reverb sends. Chords and pads sit dead centre.
- **Few sounds.** 13 synth presets, each locked to one track, and 3 drum kits.

## What the FM-1 firmwares do (the model)

Sources: SLOOP 2.8.5 guide and manual (github.com/isod89/sloop-fm1), the JamesOS manual (gjelly.com/JamesOS), a ranking of FM-1 firmwares (dreyandersson.com, December 2026: SLOOP and Felucca joint first), and S1Vave's announcement.

- **Many engines.** SLOOP has 12: analog, 4-operator FM, 6-operator FM, phase distortion, 8-bit chip, tonewheel organ, physical models (strings, bars, bells), granular, formant voice, noise, sampler. JamesOS runs all 24 engines of Plaits, the open-source Mutable Instruments module. Felucca has 13.
- **Width.** SLOOP's SUPERSAW is "eight detuned saws"; its UNISON mode spreads voices in pitch and pan ("UNISON no longer stacks its voices in phase", 2.8.4). The virtual-analog firmwares (FM-1+VA, Jangada) offer a "super" mode of 6–7 detuned oscillators and LP12/LP24/BP/HP filters. SLOOP and JamesOS both have a Pan control per track.
- **One shared library, browsed by kind.** Any of SLOOP's three synth tracks can load any of its 153 sounds, browsed as basses, keys, organs, pads, leads, plucks and bells, stabs, FX. JamesOS has 128 sounds by kind.
- **A sound never changes the mix.** SLOOP's manual: "Changing a sound … never changes the key, the chord mode, the pattern or the mix of its track."
- **Engine knobs.** Each SLOOP engine has its own EDIT knobs (ANALOG: wave, detune, mix, noise, cutoff, resonance, drive). JamesOS exposes Plaits' TIMBRE, HARMONICS and MORPH. SLOOP's envelope and LFO can target an engine's "shape" (ENV DEST and LFO DEST include SHP).
- **Genre drum kits.** SLOOP has 37 kits named by genre or machine: 808, 909, house, techno, trap, lo-fi, and more.
- **Effects** — a per-track insert, plus shared chorus, delay and reverb. The groovebox already has these.

A Rust port of Plaits' DSP exists: `mi-plaits-dsp` (github.com/sourcebox/mi-plaits-dsp-rs, MIT licence, port of Plaits firmware 1.2, all 24 engines, `no_std`). It is not published on crates.io.

## Approaches

1. **Upgrade the two engines the groovebox has** (supersaw-style unison spread, pulse wave, filter types, drive; FM grows to four operators), make tracks stereo with Pan, move to one shared library of about 30 sounds, and add genre drum kits.
2. **Approach 1, plus Plaits' 24 engines through the Rust port**, as JamesOS does, for about 50 sounds. The most variety for the work, using engines with a strong reputation. Costs a dependency taken straight from GitHub, Plaits-specific knobs, and a CPU check.
3. **Approach 1, plus hand-built copies of SLOOP's engines** (organ, plucked string and bell, chip). Closest to SLOOP's list, but slower, and every new engine would be tuned without anyone hearing it until Alex does.

**Alex picked 2.**

## Goals

1. **Stereo synth tracks and Pan.** Every synth note can be spread across left and right. Every track (drums included) gets a Pan knob.
2. **A better analog engine:**
   - unison of 1–7 copies per note, with detune and stereo width;
   - a pulse wave with adjustable width;
   - four filter types: low-pass 12 dB, low-pass 24 dB, band-pass, high-pass;
   - drive (saturation) inside the voice;
   - a pitch drop at note start, for 808-style basses.
3. **A 4-operator FM engine** replacing today's 2-operator one, modelled on SLOOP's DIGITAL engine:
   - 8 algorithms;
   - a frequency ratio for each of the three modulators;
   - FM amount, modulator decay and feedback.
4. **Plaits' engines,** used as the sound source of Plaits-based sounds. Our envelope, filter, LFO and glide still apply to them.
5. **One shared sound library:**
   - about 50 synth sounds, any of which can be loaded on Chords, Lead or Bass;
   - the sound picker groups them by kind;
   - every sound comes out at about the same loudness.
6. **Engine knobs.** A second row on the Sound page with three knobs whose names depend on the sound's engine. One of them is that engine's **Shape**, which the envelope and LFO can now move ("Env → Shape", "LFO → Shape").
7. **Four new drum kits** on the existing drum synth: 909, House, Trap, Techno.
8. **Old projects still open** and still use the sound they used. The 13 existing sounds keep their names and stay in the library, though they may be retuned (see "My calls").

## Non-goals

- Saving your own sounds (SLOOP's user presets).
- An engine picker or full engine editor; you get sounds, plus the three engine knobs.
- SLOOP's other engines that Plaits doesn't cover: sampler, sampled piano, 6-operator DX7 patch import, tonewheel rotary speaker.
- Plaits' three drum engines and a new drum engine. The new kits use the existing drum synth.
- Per-sound effects. A sound does not set the insert or the sends.
- Changing which tracks are poly or mono. Chords stays poly; Lead and Bass stay mono.
- Arpeggiator, MIDI, velocity.

## Anti-goals (failure even if it works)

- Big jumps in loudness when you switch sounds.
- Clicks, crackles or dropouts. That includes CPU overload with all three synth tracks playing full chords on the heaviest sounds.
- An old project that fails to open or comes back with a different sound.
- Knobs that do nothing on some sounds. Every knob shown changes the sound.
- Sounds that still sit dead centre and flat by default: pads, chords and supersaws come out wide.

## Constraints

- Everything stays synthesized; no sample files. Data tables built into the program count as synthesis data, not recordings, and are fine: Plaits' wavetables, and its speech engine's word data (see "My calls"). Before Round 2 starts, the builder confirms in the pinned source that the speech data is synthesis parameters and that the code and data are MIT-licensed. If either check fails, Choir and Talk Lead move to Plaits' formant speech mode or are dropped.
- Audio-thread rules from the prototype: `Engine::render` and everything it calls never allocates, frees or locks. All Plaits voices are built before audio starts (on the thread that builds the `Engine`) and only rendered afterwards. This has to be proven for the Plaits code too: the port is third-party and the rule was never checked against it.
- `mi-plaits-dsp` is not on crates.io: depend on it by git URL pinned to a specific commit.
- Plaits was designed for 48 kHz; the device rate is passed to it. 44.1 kHz devices must still play in tune.
- Lowest bar for CPU: the worst case of all three synth tracks holding 8-note chords on the heaviest sounds, plus drums, renders in well under real time on Alex's laptop. The builder sets a measured budget that leaves comfortable headroom (a test or benchmark example the plan names), and polyphony or unison limits give way before audio drops out.
- Saved files: stay JSON with serde defaults; new fields default to "as the sound is designed".

## How it works

### Signal path

Every track's signal becomes stereo, end to end:

1. The voice produces left and right.
2. The track's insert effect and its Filter knob run on both sides.
3. Pan places the result.
4. Volume and sends follow, as today.

The drum voices stay mono and are placed by Pan. The shared chorus still takes a mono input; delay and reverb already take stereo.

### Analog engine

- Each note is up to 7 copies of the oscillator pair. The copies are detuned evenly around the note and spread evenly from left to right; Width at 0 puts them all in the centre. Start phases are randomized at note start so the copies never stack in phase.
- Osc 1 and osc 2 waves: sine, triangle, saw, square, and pulse. Pulse width is set by the sound; Shape moves it.
- Filter types, per sound: LP12 (today's), LP24, BP, HP. Today's sounds use LP12 and must not change because of this.
- Drive: a saturation stage inside the voice, set per sound.
- Pitch drop: a per-sound start pitch, in semitones above the note, that falls to the note over a per-sound time.

### FM engine

Four sine operators in 8 algorithms, matching the 8 of SLOOP's DIGITAL engine (the classic 4-operator set):
- **Sound parameters:** algorithm, ratios of the three modulators, FM amount, modulator decay, feedback.
- **Shape:** moves the FM amount.
- **The two existing FM sounds** (E-Piano, FM Bass) are first re-expressed on the new engine unchanged: a 2-operator algorithm with the other operators silent, so a render before and after is equal or audibly identical. That checks the new engine. Any retuning (see "My calls") comes afterwards, as a separate step.

### Plaits engines

- Each synth voice owns one Plaits voice. A Plaits-based sound picks the engine (0–23) plus Harmonics, Timbre and Morph.
- Plaits renders in short blocks; the track still produces one sample at a time.
- **Note start:** each new note triggers the Plaits voice. Struck and plucked engines (string, modal, and so on) need the trigger to sound.
- **Loudness:** the track's amplitude envelope (the Env page) controls how loud a Plaits note is. The Plaits voice is fed through our amp envelope, or its low-pass gate is driven by it; the builder picks the one that keeps Attack, Decay, Sustain and Release meaning what they mean on other sounds. Struck sounds can still ring out naturally inside a long release.
- **Width:** Plaits' main and aux outputs are blended and placed apart by the sound, so a Plaits sound can be wide without unison.
- **Filter:** our filter follows the Plaits voice. Cutoff, Resonance, Env → Filter and LFO → Filter work on every sound; Plaits-based sounds default to an open filter.
- **Glide and mono** work as today: the note glides smoothly on mono tracks.

### Engine knobs

The Sound page gains a second row of three knobs, labelled by the current sound's engine. Each one at centre leaves the sound as designed, like every existing knob.

| Engine | Knob 1 | Knob 2 | Knob 3 |
| --- | --- | --- | --- |
| Analog | Shape (pulse width; on sounds with no pulse wave, the balance between osc 1 and osc 2) | Detune (spread of the unison copies; on 1-copy sounds, osc 2's detune) | Width (stereo spread of the copies; on 1-copy sounds, osc 1 and osc 2 placed apart) |
| FM | Shape (FM amount: brightness) | Ratio (shifts the modulators' ratios: from mellow to metallic) | Feedback |
| Plaits | Harmonics | Shape (Timbre) | Morph |

- **"Env → Shape"** joins the Env page's second row.
- **"→ Shape"** joins the LFO page's row. That gives pulse-width modulation on analog, brightness sweeps on FM, and moving timbre on Plaits.
- **Hover hints** follow the existing style: plain words, one line.

### Sound library and picker

- **One library**, grouped by kind in this order: Bass, Keys, Organ, Pad, Lead, Pluck & Bell, Stab, FX.
- **The picker** stays the dropdown it is today, showing the kinds as headings.
- **Defaults are unchanged:** Chords starts on Warm Pad, Lead on Saw Lead, Bass on Sub Bass.
- **Choosing a sound** changes only the sound. Every knob keeps its position, as today, and stays relative to the new sound. The volume, pan, insert, sends and mute/solo stay put, as in SLOOP.
- **Saved files** store the track's sound by name. An old file stores a per-track number; it maps through the old per-track lists to the same name.
- **Unknown sound names** fall back to the track's default sound.

Proposed list. Names are the builder's to adjust; the kinds and roughly how many there are of each are the design. Asterisk = existing sound; (A) analog, (F) FM, (P) Plaits.

- **Bass (9):** Sub Bass* (A), Acid Bass* (A), Pluck Bass* (A), FM Bass* (F), Reese Bass (A, unison, LP24), Fat Bass (A, LP24, drive), 808 Bass (A, pitch drop, drive), Wavefold Bass (P), Chip Bass (P).
- **Keys (5):** E-Piano* (F), Tine Keys (F), Lo-fi Keys (F, drive), Clav (A, pulse, band-pass), Bell Keys (F).
- **Organ (3):** Organ* (A), Drawbar Organ (P, additive), House Organ (F).
- **Pad (9):** Warm Pad* (A), Strings* (A), Supersaw Pad (A), Wide Pad (A), Glass Pad (F), String Machine (P), Wavetable Pad (P), Grain Cloud (P), Choir (P, speech).
- **Lead (9):** Saw Lead* (A), Square Lead* (A), Soft Sine* (A), Acid Lead* (A), Supersaw Lead (A), PWM Lead (A), Chip Lead (P), Fold Lead (P), Talk Lead (P).
- **Pluck & Bell (8):** Pluck* (A), Kalimba (P, modal), Marimba (P, modal), Music Box (F), Guitar Pluck (P, string), Harp (P, string), Steel Drum (P, modal), Big Bell (F).
- **Stab (4):** Chord Stab (P, chords), Dub Chord (P, chords), Rave Stab (A, unison), Brass Stab (F).
- **FX (3):** Noise Sweep (P, noise), Particles (P), Swarm (P).

That is 50 sounds: 13 existing, 37 new.

### Drum kits

Four new kits on today's drum synth (tune, decay, tone, noise, drive per drum, plus kit crush):
- **909:** punchy kick with click, bright hats.
- **House:** round kick, crisp clap.
- **Trap:** long booming kick, tight snare and clap.
- **Techno:** hard, short, driven.

The kits are appended after 808, Tight and Lo-fi, so old projects keep their kit.

### Tuning and Alex's ear

Nobody but Alex can hear these sounds; the builder can only measure them.
- **The builder** level-matches every sound and kit using the render example (`examples/render_presets.rs`, which renders every sound to `target/renders/`), within a tolerance the builder states, and checks for clipping, DC offset and silence.
- **Alex** then listens and gives notes, which drive one tuning pass.

## Delivery in two rounds

So Alex can play with the first half while the second is built:

1. **Round 1:** stereo and Pan, the analog upgrade, 4-operator FM, the engine knobs, Shape modulation, the shared library and picker, file migration, the four kits, and all 30 analog and FM sounds (13 existing, 17 new). The picker shows only sounds that exist; a kind with no sounds yet (FX) has no heading until Round 2.
2. **Round 2:** the Plaits dependency, the Plaits engine, and the 20 Plaits sounds. It also covers the CPU budget and the no-allocation proof for Plaits.

Each round ends in a working, mergeable state.

## My calls

1. **Shared library, track voicing unchanged.** A pad loaded on Lead plays one note at a time, because Lead is mono. Making voicing part of each sound would change how the tracks feel, and nobody asked for it.
2. **Retuning the 13 existing sounds is allowed** (for example, unison and width on Warm Pad and Strings), because "flat" is the complaint. They keep their names, so old projects open on the same sound, now sounding fuller.
3. **Pan was added** although nobody asked for it, because SLOOP and JamesOS both have it and it costs little once tracks are stereo. It sits on the Sends page, first, because that page is about where the sound goes.
4. **Sounds don't set effects.** This follows SLOOP's "never changes the mix". Character that other synths get from effects (grit, width) comes from the engine instead: drive, unison, width.
5. **Our filter stays after Plaits**, so Cutoff and Resonance mean the same on every sound.
6. **Shape is the envelope and LFO target**, rather than adding a target for every engine knob, as SLOOP does with SHP.
7. **Built-in data tables are allowed.** The "no samples" rule was about not loading recordings. Plaits' speech engine (built-in word data, the way old talking toys did it) and its wavetables are compiled into the program as synthesis data. JamesOS ships the same engines.
8. **Round 1's picker hides what isn't built yet**, instead of showing greyed-out Plaits sounds that don't work.

## Left to the builder

- DSP details: anti-aliasing of the new waves, the LP24 design, the drive curve, how the 4-operator algorithms are wired (matching the classic set), unison detune spacing, and how Plaits' low-pass gate meets our envelope.
- Exact value ranges for Ratio, Detune and Width; exact sound names; the level-matching tolerance; the CPU budget figure and how it is measured.
- How the picker draws its kind headings.
- File-format field names, keeping old files loading.
