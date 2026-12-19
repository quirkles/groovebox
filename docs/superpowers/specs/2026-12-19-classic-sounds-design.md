# Groovebox: classic sounds and punchier leads — design

Status: Alex said "just go for it" on 2026-12-19, skipping the questions. Everything below that he didn't say is my call, marked as such.
Builds on: `2026-12-16-more-sounds-design.md` (the shared library, the analog and FM engines, the engine knobs, and the Plaits Round 2 still to come).

## Intent

Alex wants more sounds before song mode: "scour the open source sound landscape for inspiration", "909s, there's a ton of vintage gear we can copy", "adopt the popular voices". He is "not blown away by the lead options, the sawtooth isn't really punchy", and wants a few more leads.

The groovebox exists to answer one question: would Alex enjoy an FM-1 running SLOOP? Weak leads and a thin library give a false "no".

He didn't name a style, so the default I proposed stands: leads first, then classic gear across house/techno, 80s/synthwave, hip-hop/lo-fi and trap.

## What the research found

Sources are in the research notes; the main ones are linked here.

- **What makes a lead punchy:** a 24 dB filter that snaps open at the start of the note and falls back fast, a little drive after the filter, an attack of 2–5 ms, and a second oscillator detuned or an octave away ([Computer Music lead patch](https://www.pressreader.com/australia/computer-music/20210324/282256668257631), [Apple subtractive guide](https://help.apple.com/logicpro/mac/9.1.6/en/logicpro/instruments/chapter_A_section_3.html)). Today's Saw Lead has a gentle 12 dB filter that barely opens (2.5 kHz plus 2 kHz of envelope), and no drive.
- **The best-evidenced classic sounds:**
  - the Minimoog lead ([Mixmag](https://mixmag.net/feature/the-10-most-influential-synths-of-all-time));
  - the Prophet-5 hard-sync lead (its manual has a "Creating a Hard-Sync Lead" section);
  - the Alpha Juno "hoover" ([Wikipedia](https://en.wikipedia.org/wiki/Hoover_sound));
  - the SH-101's saw plus square sub ([Roland via MusicRadar](https://musicradar.com/news/4-legendary-bass-synths-how-they-work-1)).
- **Engine features that unlock the most of them:** hard sync, pulse-width movement inside a sound (hoover, Juno-style strings), and a square sub-oscillator (SH-101).
- **Drum machines our drum synth can approximate:** the TR-606, the CR-78 and the SP-1200's crunch (its grit is sample-rate reduction, which the kit crush does). The LinnDrum plays recordings, so a synth can't get close.
- **The Plaits port** (`mi-plaits-dsp`, MIT, active as of November 2026) also has models of the 808 and 909 kick, snare and hi-hat circuits ("analog" and "synthetic" drums). They suit Round B.

## Approaches

1. **New presets only, on today's engines.** Fastest, but the Prophet sync lead, the hoover and the SH-101 sounds can't be made properly.
2. **New presets plus three small engine additions** (hard sync, pulse-width movement, square sub), then Plaits in the next round. This gets the best-loved classic sounds right at small cost. **My call.**
3. **Plaits first.** More variety per hour, but Plaits doesn't fix the leads Alex is complaining about, and it's the bigger, riskier change.

## Delivery

- **Round A (this design):** the engine additions, a punchier Saw Lead, 12 new sounds and 3 new kits. It comes to Alex as a pull request to listen to.
- **Round B (next):** Plaits per the approved Round 2 design, plus Plaits' drum models for more authentic vintage kits. Drums were a non-goal there; they're in now because Alex asked for vintage gear. Round B gets its own design update and plan.

## Goals (Round A)

### 1. Three analog engine additions

All three default to off, so every existing sound is unchanged, and the golden test of the original sounds still passes untouched.

- **Hard sync** (`sync: bool`). Each copy's osc 2 restarts its cycle whenever its osc 1 completes one. The jump at the restart is smoothed the same way the saw's edge already is (PolyBLEP), so it doesn't alias harshly.
  - **Filter envelope to osc 2 pitch** (`osc2_env_semitones`, default 0). The sound's filter envelope bends osc 2 up by up to this many semitones. With sync on, that gives the classic sweep by itself (the Prophet's Poly-Mod). It works without sync too.
  - **Shape on a sync sound** moves osc 2's pitch, from its designed interval down to unison and up to two octaves above. At 0.5 the sound plays as designed, as with every knob. This means Env → Shape and LFO → Shape sweep the sync too.
- **Pulse-width movement** (`pwm: Pwm { rate_hz, depth }`, default depth 0). A pulse wave's width swings by ±depth around its setting at `rate_hz`. Each note starts the swing at a random point, so chords shimmer rather than move in step. The Shape knob still sets the centre the width swings around.
- **Square sub** (`sub_wave`, default sine). The sub-oscillator an octave down can be a square, as on the SH-101.

The Shape knob's hover hint gains "on sync sounds, the synced oscillator's pitch".

### 2. A punchier Saw Lead

It keeps its name, so old projects open on it, now punchier. My call, consistent with the earlier design's rule that existing sounds may be retuned.

The new recipe:
- two saws 7 cents apart, 3 unison copies;
- a 24 dB filter at about 900 Hz that snaps open by about 3.5 kHz and falls back within about 0.3 s;
- drive 0.3, a 3 ms attack, and the same glide.

### 3. Twelve new sounds

Names avoid brand names but may use model numbers, like the existing "808 Bass". The numbers are starting points for the builder to tune by measurement, then by Alex's ear.

| Kind | Name | Inspiration | Recipe outline |
| --- | --- | --- | --- |
| Lead | Mini Lead | Minimoog lead | Saw plus a saw an octave down, slightly detuned; LP24 with resonance; snap envelope; drive; glide |
| Lead | Sync Lead | Prophet-5 sync lead | Saw synced to saw, osc 2 a fifth up, envelope sweeps osc 2 up an octave; LP24; drive |
| Lead | Hoover Lead | Alpha Juno hoover | Pulse with fast width movement plus saw, 7 wide copies, falls an octave into the note; drive |
| Lead | 101 Lead | SH-101 lead | Square plus square sub; LP24 with resonance; snap envelope; drive |
| Lead | G-Funk Lead | Minimoog whistle lead, West-Coast hip-hop | Saw through a dark, resonant LP24 with a fast envelope "wow"; long glide |
| Lead | Brass Lead | Prophet and Oberheim brass | Saw plus pulse, 3 copies; filter opens over about 50 ms (brass swell); drive |
| Lead | Trap Lead | Modern trap pluck lead | 5 copies of detuned saws; LP24 pluck envelope; drive 0.5; a short pitch drop |
| Bass | 101 Bass | SH-101 bass | Saw plus square sub; LP24 with resonance; snappy envelope |
| Pad | PWM Strings | Juno-style strings | Pulse with slow width movement, 3 wide copies; slow attack and release |
| Pad | Dusty Pad | Lo-fi hip-hop pad | Two detuned saws, dark LP12, a little noise and drive; slow attack; wide |
| Keys | House Piano | Korg M1 house piano (sampled, so an FM approximation) | Bright, percussive FM piano |
| Stab | Sync Stab | Sync stabs | Sync sound with a fast envelope, for chords |

The library goes from 30 to 42 sounds. The picker groups them by kind as today.

### 4. Three new drum kits

They're appended after Techno, so old projects keep their kit.
- **606:** a short, tight, two-tone kick, a snappy snare and tinny hats.
- **CR-78:** soft, round, vintage. Quiet clicks, gentle hats, a woody cowbell.
- **Boom Bap:** SP-1200-style hip-hop. A heavy, short kick, a crunchy snare, and kit crush doing the sample-rate grit.

## Non-goals

- Ring mod, a built-in chorus per sound, and a per-sound click layer. The evidence is thin, or they clash with "a sound never changes the mix".
- A LinnDrum-style kit, which a synth can't approximate.
- Changing the knobs, pages, or which tracks are poly or mono.
- Round B work: Plaits, its drum models, and the 20 Plaits sounds.

## Anti-goals

- Any existing sound other than Saw Lead changes.
- Big jumps in loudness between sounds.
- Harsh aliasing on the sync sounds at high notes.
- A knob that does nothing on a new sound.
- New bass sounds that vanish on laptop speakers.

## Checks

The existing library tests apply to every new sound and kit:
- loudness within 4 dB of the middle sound;
- no DC offset;
- pads come out wide;
- bass sounds carry on laptop speakers;
- every drum is audible and dies away;
- the closed hat sits near the clap, and the low tom near the high tom, on laptop speakers.

New checks:
- **Sync:** osc 2 repeats at osc 1's period. The output stays bounded. With sync off, it's identical to today.
- **Envelope to osc 2 pitch:** osc 2's pitch rises with the envelope.
- **Shape on sync sounds:** it moves the sound, and 0.5 leaves it exactly as designed.
- **Pulse-width movement:** the time a pulse spends high changes over the swing.
- **Square sub:** the square sub has the odd harmonics of a square an octave down.
- **Punchy leads snap:** Saw Lead, Mini Lead, 101 Lead, G-Funk Lead and Trap Lead are clearly brighter in their first 50 ms than at 400 ms. Today's Saw Lead fails this.
- **The golden test** of the original sounds still passes with no new expected values.

The render example re-renders every sound and kit for Alex to listen to.

## My calls

1. Approach 2, and leads first, because Alex singled them out.
2. Saw Lead is retuned in place, rather than added next to a punchy copy.
3. Shape on a sync sound moves the sync pitch, because that's the sync sound's most expressive control.
4. Model numbers in names ("101 Lead", "606"), matching the existing "808" and "909".
5. House Piano is an FM approximation of a sampled piano. It may not land; Alex's ear decides.

## Left to the builder

- Exact recipe numbers, within the outlines above, tuned by measurement.
- The sync anti-aliasing detail.
- The rate of the random start points for pulse-width movement.
