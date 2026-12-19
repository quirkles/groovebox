# Groovebox

A small four-track groovebox for your laptop: chords, lead, bass and drums, played live on the
keyboard into a looping pattern. It's loosely modelled on the
[SLOOP](https://github.com/isod89/sloop-fm1) firmware for the M-VAVE FM-1, and built to find out
whether that way of making tunes is fun before buying the hardware.

It's an early personal project, so expect rough edges.

## Download

Get the latest version from [Releases](https://github.com/quirkles/groovebox/releases/latest).

**Mac** (macOS 11 or later, Apple silicon or Intel): download `Groovebox-…-macos.zip`, open it,
and drag Groovebox to Applications.

The app isn't signed with an Apple developer account, so macOS blocks it the first time. Open it
once and click **Done** on the warning. Then go to System Settings → Privacy & Security, scroll
down, and click **Open Anyway** next to the message about Groovebox. After that it opens normally.

**Windows** (64-bit Windows 10 or 11): download `Groovebox-…-windows.zip`, extract it, and run
`Groovebox.exe`. If SmartScreen says "Windows protected your PC", click **More info**, then
**Run anyway**. The Windows build hasn't been tried on a real PC yet, so please report anything odd.

**Build it yourself** (anywhere Rust 1.95 or later runs):

```sh
cargo install --git https://github.com/quirkles/groovebox --locked
groovebox
```

## Before you play

Use wired headphones or your speakers. Bluetooth headphones add around 200 ms of delay, which
makes playing feel broken. The app shows a warning when the delay is over 40 ms.

## Making a loop

1. Press **Space** to start the loop and **Enter** to record.
2. Press **4** for the drums and tap **A** (kick) and **S** (snare) along with it. What you play
   is added to the loop and keeps playing back.
3. Press **3** for bass, **2** for lead or **1** for chords, and play over the top. On the chords
   track, each key plays a whole chord while **Chord mode** is ticked.
4. Fix things in the grid: click to add notes, right-click to delete them, drag to move them.

Each track has a sound picker (42 sounds, or 10 drum kits) and pages of knobs: Sound, Env, LFO,
Insert and Sends. Hover over a knob to see what it does.

## Keys

On Windows, use **Ctrl** wherever this says **Cmd**.

| Keys | What they do |
| --- | --- |
| A S D F G H J K L ; | Notes C D E F G A B C D E |
| W E T Y U O P | The sharps in between (C# D# F# G# A# C# D#) |
| Z / X | Octave down / up |
| 1 2 3 4 | Pick a track: Chords, Lead, Bass, Drums |
| Shift + 1–4 | Mute that track |
| Space | Play / stop |
| Enter | Record on / off |
| Cmd+Z, Shift+Cmd+Z | Undo, redo |
| Cmd+S, Cmd+O | Save, open |
| Cmd+A, Cmd+C, Cmd+X, Cmd+V | Select all, copy, cut, paste |
| Delete, Esc | Delete the selection, clear the selection |

On the drum track, A S D F G H J K play kick, snare, clap, closed hat, open hat, low tom,
high tom and cowbell.

## Development

```sh
cargo test --lib                                   # the tests
cargo run --release                                # the app
cargo run --release --example render_presets       # renders every sound to target/renders/
scripts/package-macos.sh                           # builds dist/Groovebox-…-macos.zip
```

The design notes and plans are in `docs/superpowers/`.
