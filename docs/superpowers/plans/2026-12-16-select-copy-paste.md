# Select, Copy, Paste, Delete and Solo Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Box and whole-bar selection on the note and drum grids with Cmd+A/C/X/V, Delete and Esc, group dragging on the note grid, and a Solo button per track.

**Architecture:** All selection and clipboard rules are pure functions over `Pattern` in a new `src/project/selection.rs`, driven by new `Session` methods (UI thread only, undo through the existing whole-pattern history). The grids gain box-drag gestures and report what was selected and which bar the pointer is over; a new bar-number strip sits above each grid. Solo is a saved `TrackParams` field; the engine silences tracks through one pure `silenced()` function, so the audio thread's rules don't change.

**Tech Stack:** Rust 2024, eframe/egui 0.38.1, existing crates only.

**Spec:** `docs/superpowers/specs/2026-12-16-select-copy-paste-design.md`

## Global Constraints

- Work on a branch `select-copy` cut from `main`; never commit to `main` directly.
- No new dependencies. egui 0.38 API (`Id::unique`, not the deprecated `Id::new`).
- The audio thread (`Engine::render` and everything it calls) never allocates, frees or locks.
- All editing goes through `Session` on the UI thread. Each delete, cut, paste and drag is one undo step via `History::checkpoint`; call `self.recorder.reset_checkpoint()` after every edit, as existing edits do.
- Timing: `TICKS_PER_STEP` 24, `STEPS_PER_BAR` 16, `TICKS_PER_BAR` 384 (`crate::music::timing`). Loops are 1, 2 or 4 bars. Bars are 0-based in code and shown 1-based.
- A note is named by its `(start, pitch)` key, which a `Pattern` keeps unique; `Pattern::insert` replaces a note with the same key.
- Drum hits are notes whose pitch is the drum number 0–7; their start may be off the step grid (recorded unquantised).
- Old project files must load; new fields default (`#[serde(default)]` on `TrackParams` already does this).
- Never launch the GUI normally (it grabs keyboard focus). Check visuals with `GROOVEBOX_SNAPSHOT=… target/release/groovebox`.
- Test-first: write the test, watch it fail, implement, watch it pass. Verification command for every task: `cargo test --lib`. The build stays at zero warnings (`cargo build --release --all-targets`).
- Commit messages end with `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`.

## Review Focus

1. **Cmd+V with nothing (or someone else's text) on the Mac clipboard** must still paste the app's notes. egui turns Cmd+C/X/V into clipboard events by default and sends no paste event at all when the system clipboard is empty. Test: `copy_and_paste_keys_reach_the_app` (Task 3).
2. **Dragging a selection across other notes** must only replace a note where the selection is finally dropped, not every note it passes over. Test: `dragging_a_selection_over_a_note_leaves_that_note_alone` (Task 3).
3. **Notes outside the three visible octaves**: a box never selects them, a bar selection always does. Tests: `box_selects_notes_it_touches_and_ignores_off_screen_ones` (Task 4), `bars_take_notes_starting_in_them_at_any_pitch` (Task 2).
4. **Pasting near the end of the loop, or a 2-bar copy into a 1-bar loop**: what falls past the end is dropped, a note running over is shortened. Test: `paste_drops_what_falls_past_the_loop_and_trims_what_runs_over` (Task 2).
5. **Everything that worked before still works with nothing selected**: plain A plays a note, Esc still closes a dropdown, a click still adds a note. Tests: `clipboard_shortcuts_map`, `escape_still_reaches_widgets` (Task 3); existing grid and session tests stay green.

---

### Task 1: Solo

**Files:**
- Modify: `src/project/model.rs` (TrackParams, new fn), `src/audio/engine.rs` (render, mix), `src/ui/tracks.rs` (track rows), `src/project/file.rs` (test only)

**Interfaces:**
- Produces: `TrackParams.solo: bool` (default `false`, after `muted`); `pub fn silenced(params: &[TrackParams; 4]) -> [bool; 4]` in `model.rs` (re-exported through `crate::project::*`): a track is silenced when muted, or when any track is soloed and it isn't.

- [ ] **Step 1: Create the branch.** `git checkout -b select-copy main`

- [ ] **Step 2: Write the failing tests**

In `model.rs` tests:
```rust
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
```
In `file.rs` tests:
```rust
#[test]
fn solo_round_trips_and_old_files_have_none() {
    let old = load_json(&serde_json::json!({"tracks": [{}, {}, {}, {}]}));
    assert!(old.tracks.iter().all(|t| !t.params.solo));
    let (_dir, path) = temp();
    let mut p = Project::default();
    p.tracks[2].params.solo = true;
    save(&p, &path).unwrap();
    assert!(load(&path).unwrap().tracks[2].params.solo);
}
```
In `engine.rs` tests:
```rust
#[test]
fn soloing_a_track_silences_the_others() {
    let mut r = rig();
    r.send(AudioCommand::SetTrackParams { track: Bass, params: TrackParams { solo: true, ..TrackParams::default() } });
    r.send(on(Chords, 60));
    assert!(r.render(0.5, 2).iter().all(|x| *x == 0.0));
    r.send(on(Bass, 36));
    assert!(r.render(0.5, 2).iter().any(|x| *x != 0.0));
}
```

- [ ] **Step 3: Run them.** `cargo test --lib solo` — Expected: compile errors (`solo`, `silenced` don't exist).

- [ ] **Step 4: Implement.** Add the field and `silenced`. In `Engine`, keep a `silenced: [bool; 4]` field, recompute it at the top of `render` from `self.params`, pass it to `self.seq.advance` in place of the muted array, and test it in `mix_frame` in place of `self.params[i].muted`. In the track list (`track_panel`), add `egui::Button::selectable(solo, "S")` after the M button with hover text `"Solo: hear only soloed tracks"`.

- [ ] **Step 5: Run them.** `cargo test --lib` — Expected: all pass, including the existing `muted_track_is_silent` and `muted_track_schedules_nothing`.

- [ ] **Step 6: Commit.** `git commit -am "feat: Solo button on each track"` (with the attribution line).

---

### Task 2: Selection and clipboard rules

**Files:**
- Create: `src/project/selection.rs`
- Modify: `src/project/mod.rs` (`pub mod selection;`)

**Interfaces:**
- Consumes: `Pattern` (`notes()`, `insert`, `find`, `remove_at`), `Note`, `TrackId`, timing constants.
- Produces (all in `crate::project::selection`):
```rust
/// (start tick, pitch): unique within a pattern.
pub type NoteKey = (u32, u8);

#[derive(Clone, Debug, PartialEq)]
pub struct Selection {
    pub track: TrackId,
    pub keys: Vec<NoteKey>,
    /// Whole bars (0-based, sorted) when made from the bar strip or Cmd+A; empty for a box.
    pub bars: Vec<u32>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Clipboard {
    /// Copied from a synth track (true) or the drum track (false).
    pub synth: bool,
    /// The first bar the copy came from.
    pub origin_bar: u32,
    /// Starts are relative to the first tick of `origin_bar`.
    pub notes: Vec<Note>,
    /// Whole bars copied, relative to `origin_bar`; empty for a box copy.
    pub bar_offsets: Vec<u32>,
}

/// Keys of every note that starts in one of `bars`, at any pitch, in pattern order.
pub fn notes_in_bars(pattern: &Pattern, bars: &[u32]) -> Vec<NoteKey>;
/// None when there is nothing to copy (no keys and no bars). With bars, origin_bar is the
/// lowest bar; without, it is the bar of the earliest note.
pub fn copy(pattern: &Pattern, keys: &[NoteKey], bars: &[u32], synth: bool) -> Option<Clipboard>;
pub fn delete(pattern: &mut Pattern, keys: &[NoteKey]);
/// Pastes with `origin_bar` landing on `at_bar`. Whole-bar clips first empty each destination
/// bar (`at_bar + offset`) inside the loop. Notes starting at or past `loop_ticks` are dropped,
/// notes running past it are shortened. Returns the pasted keys in pattern order.
pub fn paste(pattern: &mut Pattern, clip: &Clipboard, at_bar: u32, loop_ticks: u32) -> Vec<NoteKey>;
/// Moves the notes by whole steps and semitones, clamping the deltas so every note stays inside
/// [0, loop_ticks) (start + len ≤ loop_ticks) and pitch 0..=127. Removes them all, then inserts
/// them moved, so a moved note replaces only a note it lands on. Returns the new keys in pattern order.
pub fn move_keys(pattern: &mut Pattern, keys: &[NoteKey], d_steps: i32, d_pitch: i32, loop_ticks: u32) -> Vec<NoteKey>;
```

- [ ] **Step 1: Write the failing tests** in `selection.rs` (helpers: `const BAR: u32 = TICKS_PER_BAR;`, `fn n(start: u32, pitch: u8) -> Note` one step long at velocity 0.8, `fn pat(notes: &[Note]) -> Pattern`, `fn keys(p: &Pattern) -> Vec<NoteKey>`):
```rust
#[test]
fn bars_take_notes_starting_in_them_at_any_pitch() {
    let p = pat(&[n(0, 10), n(BAR - 24, 120), n(BAR, 60), Note { len: BAR, ..n(BAR / 2, 64) }]);
    assert_eq!(notes_in_bars(&p, &[0]), [(0, 10), (BAR / 2, 64), (BAR - 24, 120)]);
    assert_eq!(notes_in_bars(&p, &[1]), [(BAR, 60)]);
}

#[test]
fn box_copy_keeps_each_notes_place_in_its_bar() {
    let mut p = pat(&[n(BAR + 96, 60), n(BAR + 192, 62)]);
    let clip = copy(&p, &[(BAR + 96, 60), (BAR + 192, 62)], &[], true).unwrap();
    assert_eq!(clip.origin_bar, 1);
    assert_eq!(paste(&mut p, &clip, 3, 4 * BAR), [(3 * BAR + 96, 60), (3 * BAR + 192, 62)]);
    assert_eq!(p.notes().len(), 4);
}

#[test]
fn box_paste_adds_alongside_what_is_there() {
    let mut p = pat(&[n(0, 60), n(BAR + 48, 67)]);
    let clip = copy(&p, &[(0, 60)], &[], true).unwrap();
    paste(&mut p, &clip, 1, 2 * BAR);
    assert_eq!(keys(&p), [(0, 60), (BAR, 60), (BAR + 48, 67)]);
}

#[test]
fn whole_bars_replace_what_is_there() {
    let mut p = pat(&[n(0, 60), n(BAR + 48, 67)]);
    let clip = copy(&p, &notes_in_bars(&p, &[0]), &[0], true).unwrap();
    paste(&mut p, &clip, 1, 2 * BAR);
    assert_eq!(keys(&p), [(0, 60), (BAR, 60)]);
}

#[test]
fn an_empty_copied_bar_clears_its_destination() {
    let mut p = pat(&[n(BAR, 60)]);
    let clip = copy(&p, &[], &[0], true).unwrap();
    paste(&mut p, &clip, 1, 2 * BAR);
    assert!(p.notes().is_empty());
}

#[test]
fn only_the_bars_copied_are_replaced() {
    let mut p = pat(&[n(0, 60), n(2 * BAR, 64), n(2 * BAR + 24, 50), n(3 * BAR + 48, 70)]);
    let clip = copy(&p, &notes_in_bars(&p, &[0, 2]), &[0, 2], true).unwrap();
    paste(&mut p, &clip, 1, 4 * BAR);
    assert_eq!(keys(&p), [(0, 60), (BAR, 60), (2 * BAR, 64), (2 * BAR + 24, 50), (3 * BAR, 64), (3 * BAR + 24, 50)]);
}

#[test]
fn paste_drops_what_falls_past_the_loop_and_trims_what_runs_over() {
    let p = pat(&[Note { len: 96, ..n(BAR - 48, 60) }, n(BAR + 24, 62)]);
    let clip = copy(&p, &notes_in_bars(&p, &[0, 1]), &[0, 1], true).unwrap();
    let mut one_bar = Pattern::default();
    assert_eq!(paste(&mut one_bar, &clip, 0, BAR), [(BAR - 48, 60)]);
    assert_eq!(one_bar.notes()[0].len, 48);
}

#[test]
fn copying_nothing_gives_no_clipboard() {
    assert_eq!(copy(&Pattern::default(), &[], &[], true), None);
}

#[test]
fn delete_removes_only_the_keys_given() {
    let mut p = pat(&[n(0, 60), n(24, 62), n(48, 64)]);
    delete(&mut p, &[(0, 60), (48, 64), (96, 1)]);
    assert_eq!(keys(&p), [(24, 62)]);
}

#[test]
fn moving_keeps_the_group_inside_the_loop_and_pitch_range() {
    let mut p = pat(&[n(24, 126), n(96, 120), n(BAR, 0)]);
    assert_eq!(move_keys(&mut p, &[(24, 126), (96, 120)], -5, 5, 2 * BAR), [(0, 127), (72, 121)]);
    assert!(p.find(BAR, 0).is_some());
    assert_eq!(move_keys(&mut p, &[(BAR, 0)], 100, -3, 2 * BAR), [(2 * BAR - 24, 0)]);
}

#[test]
fn a_moved_note_replaces_one_it_lands_on() {
    let mut p = pat(&[n(0, 60), n(24, 60)]);
    assert_eq!(move_keys(&mut p, &[(0, 60)], 1, 0, BAR), [(24, 60)]);
    assert_eq!(p.notes().len(), 1);
}
```

- [ ] **Step 2: Run them.** `cargo test --lib selection` — Expected: compile errors (module empty / functions missing). Stub the signatures with `todo!()` and re-run: every test FAILS with "not yet implemented".

- [ ] **Step 3: Implement** the five functions to the doc comments above.

- [ ] **Step 4: Run them.** `cargo test --lib` — Expected: all pass.

- [ ] **Step 5: Commit.** `git add src/project && git commit -m "feat: selection and clipboard rules"` (with the attribution line).

---

### Task 3: Session actions and keyboard shortcuts

**Files:**
- Modify: `src/session.rs`, `src/input/keymap.rs`, `src/input/live.rs`, `src/ui/note_grid.rs` (`NoteEdit` variants only), `src/ui/app.rs` (raw key hook), `src/ui/tracks.rs` (track label click), `src/ui/mod.rs`, `src/main.rs`

**Interfaces:**
- Consumes: everything Task 2 produces.
- Produces:
  - `KeyAction::{Copy, Cut, Paste, SelectAll, DeleteSelection, ClearSelection}` and `Action::{Copy, Cut, Paste, SelectAll, DeleteSelection, ClearSelection}`. `map_key`: Cmd+C/X/V/A → Copy/Cut/Paste/SelectAll (checked in the Cmd branch, before plain keys); `Backspace` or `Delete` → DeleteSelection; `Escape` → ClearSelection.
  - `pub fn swallows(key: Key, mods: Modifiers) -> bool` in `keymap.rs`: true when `map_key` maps the key, except `Escape`, which widgets also see. `app.rs`'s `raw_input_hook` keeps an event when `!swallows(..)`.
  - `pub fn native_options(snapshot: bool) -> eframe::NativeOptions` in `src/ui/mod.rs`: what `main.rs` builds today (viewport, `with_active(false)` when `snapshot`, the no-vsync surface), plus `clipboard_shortcuts: false` so Cmd+C/X/V arrive as key events. `main.rs` calls it.
  - `NoteEdit::{BeginSelectionDrag, MoveSelection { d_steps: i32, d_pitch: i32 }, EndSelectionDrag}`. `MoveSelection` deltas are measured from where the drag began, not from the previous frame.
  - On `Session`:
```rust
/// The bar under the mouse pointer over a grid or bar strip; set by the UI every frame.
pub paste_bar: Option<u32>,
pub fn select_track(&mut self, track: TrackId);      // also clears the selection; all track switches go through it
pub fn selected_keys(&self) -> Vec<NoteKey>;         // for the track on screen, only notes that still exist
pub fn selected_bars(&self) -> Vec<u32>;             // for the track on screen
pub fn select_keys(&mut self, keys: Vec<NoteKey>);   // a box result; empty clears
pub fn click_bar(&mut self, bar: u32, shift: bool);  // plain: just this bar; shift: add or remove it
pub fn select_all(&mut self);                        // every bar of the loop
pub fn clear_selection(&mut self);
pub fn delete_selection(&mut self);                  // one undo step; nothing selected: no-op, no checkpoint
pub fn copy_selection(&mut self);
pub fn cut_selection(&mut self);                     // copy, then delete
pub fn paste(&mut self);                             // at paste_bar, else the clip's origin_bar; wrong kind or empty: no-op
pub fn has_clipboard(&self) -> bool;
```
  For a bar selection, `selected_keys()` is recomputed from the bars each time (`notes_in_bars` on the current pattern), so notes recorded into a selected bar afterwards are included. Selection is cleared by `select_track`, `undo`, `redo`, `set_loop_bars`, `clear_track` and `load_project`. The clipboard survives all of them. After `paste`, the pasted keys become the selection (with no bars). `BeginSelectionDrag` takes an undo checkpoint and remembers the track's pattern and the selected keys; each `MoveSelection` restores that pattern and applies `move_keys` from the remembered keys, then updates the selection; `EndSelectionDrag` forgets them.

- [ ] **Step 1: Write the failing tests.**

`keymap.rs`:
```rust
#[test]
fn clipboard_shortcuts_map() {
    let cmd = Modifiers::COMMAND;
    assert_eq!(map_key(Key::C, cmd), Some(KeyAction::Copy));
    assert_eq!(map_key(Key::X, cmd), Some(KeyAction::Cut));
    assert_eq!(map_key(Key::V, cmd), Some(KeyAction::Paste));
    assert_eq!(map_key(Key::A, cmd), Some(KeyAction::SelectAll));
    assert_eq!(map_key(Key::Backspace, Modifiers::NONE), Some(KeyAction::DeleteSelection));
    assert_eq!(map_key(Key::Delete, Modifiers::NONE), Some(KeyAction::DeleteSelection));
    assert_eq!(map_key(Key::Escape, Modifiers::NONE), Some(KeyAction::ClearSelection));
    assert_eq!(map_key(Key::A, Modifiers::NONE), Some(KeyAction::Note(0)));
    assert_eq!(map_key(Key::X, Modifiers::NONE), Some(KeyAction::OctaveUp));
}

#[test]
fn escape_still_reaches_widgets() {
    assert!(!swallows(Key::Escape, Modifiers::NONE));
    assert!(swallows(Key::Backspace, Modifiers::NONE));
    assert!(swallows(Key::Space, Modifiers::NONE));
    assert!(!swallows(Key::Q, Modifiers::NONE));
}
```
`live.rs` (extend the existing `cmd` helper's tests): `assert_eq!(t.cmd(C), [Action::Copy]);` and likewise X → Cut, V → Paste, A → SelectAll; `assert_eq!(t.press(Backspace), [Action::DeleteSelection]);`, `assert_eq!(t.press(Escape), [Action::ClearSelection]);`.

`ui/mod.rs`:
```rust
#[test]
fn copy_and_paste_keys_reach_the_app() {
    assert!(!native_options(false).clipboard_shortcuts);
}
```
`session.rs` (helpers: `const BAR: u32 = TICKS_PER_BAR;`, `fn n(start: u32, pitch: u8) -> Note`, `fn add(s: &mut Session, track: TrackId, notes: &[Note])`, `fn keys(s: &Session, track: TrackId) -> Vec<NoteKey>`, `const CMD: Modifiers = Modifiers::COMMAND;`):
```rust
#[test]
fn select_all_then_delete_is_one_undo_step() {
    let mut s = session();
    add(&mut s, Chords, &[n(0, 60), n(BAR, 64)]);
    press(&mut s, A, CMD, Instant::now());
    press(&mut s, Backspace, NONE, Instant::now());
    assert!(keys(&s, Chords).is_empty());
    s.undo();
    assert_eq!(keys(&s, Chords), [(0, 60), (BAR, 64)]);
}

#[test]
fn switching_tracks_clears_the_selection_but_keeps_the_clipboard() {
    let mut s = session();
    add(&mut s, Chords, &[n(48, 60)]);
    s.select_all();
    s.copy_selection();
    s.select_track(Bass);
    s.select_track(Chords);
    assert!(s.selected_keys().is_empty());
    assert!(s.has_clipboard());
}

#[test]
fn paste_goes_to_the_bar_under_the_pointer() {
    let mut s = session();
    add(&mut s, Chords, &[n(48, 60)]);
    s.click_bar(0, false);
    s.copy_selection();
    s.paste_bar = Some(1);
    s.paste();
    assert_eq!(keys(&s, Chords), [(48, 60), (BAR + 48, 60)]);
    assert_eq!(s.selected_keys(), [(BAR + 48, 60)]);
}

#[test]
fn paste_without_the_pointer_goes_back_where_it_came_from() {
    let mut s = session();
    s.select_track(Lead);
    add(&mut s, Lead, &[n(BAR + 96, 72)]);
    s.click_bar(1, false);
    s.copy_selection();
    s.select_track(Bass);
    s.paste_bar = None;
    s.paste();
    assert_eq!(keys(&s, Bass), [(BAR + 96, 72)]);
}

#[test]
fn drums_do_not_paste_into_a_synth_track() {
    let mut s = session();
    s.select_track(Drums);
    add(&mut s, Drums, &[n(0, 0)]);
    s.select_all();
    s.copy_selection();
    s.select_track(Bass);
    s.paste();
    assert!(keys(&s, Bass).is_empty());
    assert_eq!(s.history.undo_len(), 0);
}

#[test]
fn cut_copies_then_deletes() {
    let mut s = session();
    add(&mut s, Chords, &[n(0, 60)]);
    s.select_keys(vec![(0, 60)]);
    s.cut_selection();
    assert!(keys(&s, Chords).is_empty());
    s.paste_bar = Some(1);
    s.paste();
    assert_eq!(keys(&s, Chords), [(BAR, 60)]);
}

#[test]
fn shift_clicking_a_bar_adds_or_removes_it() {
    let mut s = session();
    s.click_bar(0, false);
    s.click_bar(1, true);
    assert_eq!(s.selected_bars(), [0, 1]);
    s.click_bar(0, true);
    assert_eq!(s.selected_bars(), [1]);
    s.click_bar(0, false);
    assert_eq!(s.selected_bars(), [0]);
}

#[test]
fn undo_loop_change_clear_and_open_each_clear_the_selection() {
    let mut s = session();
    add(&mut s, Chords, &[n(0, 60)]);
    let reset = |s: &mut Session| s.select_keys(vec![(0, 60)]);
    reset(&mut s);
    s.undo();
    assert!(s.selected_keys().is_empty());
    reset(&mut s);
    s.set_loop_bars(LoopBars::Four);
    assert!(s.selected_keys().is_empty());
    reset(&mut s);
    s.clear_track(Chords);
    assert!(s.selected_keys().is_empty());
    add(&mut s, Chords, &[n(0, 60)]);
    reset(&mut s);
    s.load_project(s.project.clone(), PathBuf::from("song.groove"), &mut vec![]);
    assert!(s.selected_keys().is_empty());
}

#[test]
fn deleted_notes_drop_out_of_the_selection() {
    let mut s = session();
    add(&mut s, Chords, &[n(0, 60), n(24, 62)]);
    s.select_keys(vec![(0, 60), (24, 62)]);
    s.apply_note_edit(Chords, NoteEdit::Delete { start: 0, pitch: 60 });
    assert_eq!(s.selected_keys(), [(24, 62)]);
}

#[test]
fn dragging_a_selection_over_a_note_leaves_that_note_alone() {
    let mut s = session();
    add(&mut s, Chords, &[n(0, 62), n(24, 62)]);
    s.select_keys(vec![(0, 62)]);
    s.apply_note_edit(Chords, NoteEdit::BeginSelectionDrag);
    s.apply_note_edit(Chords, NoteEdit::MoveSelection { d_steps: 1, d_pitch: 0 }); // lands on (24, 62)
    s.apply_note_edit(Chords, NoteEdit::MoveSelection { d_steps: 2, d_pitch: 0 }); // moves on past it
    s.apply_note_edit(Chords, NoteEdit::EndSelectionDrag);
    assert_eq!(keys(&s, Chords), [(24, 62), (48, 62)]);
    assert_eq!(s.selected_keys(), [(48, 62)]);
    s.undo();
    assert_eq!(keys(&s, Chords), [(0, 62), (24, 62)]);
}
```
Update any existing test that assigns `s.selected = …` only if it no longer compiles; `selected` stays a public field for reading.

- [ ] **Step 2: Run them.** `cargo test --lib` — Expected: compile errors for the missing variants and methods. Add them as `todo!()` stubs and re-run: the new tests FAIL; every existing test still passes.

- [ ] **Step 3: Implement** to the Interfaces above. Route the new `Action`s in `Session::key`; route the three new `NoteEdit`s in `apply_note_edit`; switch `tracks.rs`'s track-label click and `Action::SelectTrack` to `select_track`; move the options code from `main.rs` into `native_options`.

- [ ] **Step 4: Run them.** `cargo test --lib` — Expected: all pass. `cargo build --release --all-targets` — Expected: zero warnings.

- [ ] **Step 5: Commit.** `git commit -am "feat: select, copy, cut, paste and delete in the session, with shortcuts"` (with the attribution line).

---

### Task 4: Note grid selection and the bar strip

**Files:**
- Create: `src/ui/bar_strip.rs`
- Modify: `src/ui/grid_geom.rs`, `src/ui/note_grid.rs`, `src/ui/app.rs`, `src/ui/mod.rs` (`mod bar_strip;`)

**Interfaces:**
- Consumes: Task 3's `Session` methods, `NoteEdit` selection variants, `NoteKey`.
- Produces:
  - `GridGeom::bar_at(&self, x: f32) -> Option<u32>`: the bar (16 columns each) under `x`, `None` outside the grid's x range.
  - `bar_strip(ui: &mut egui::Ui, label_w: f32, cols: u32, selected_bars: &[u32], paste_target: bool) -> BarStripOutput` with `pub struct BarStripOutput { pub clicked: Option<(u32, bool)>, pub hovered_bar: Option<u32> }` (`bool` = Shift held). A strip about 18 px tall across the full width, bars laid over `[left + label_w, right]` so they line up with the grid below; numbers shown 1-based; selected bars highlighted; when `paste_target`, the hovered bar faintly highlighted.
  - `pub fn notes_in_box(geom: &GridGeom, top_pitch: u8, notes: &[Note], area: Rect) -> Vec<NoteKey>` in `note_grid.rs`: keys of notes whose drawn rectangle intersects `area`; notes above `top_pitch` or below the bottom row are never included.
  - `note_grid` takes a new `selected: &[NoteKey]` parameter and returns `NoteGridOutput { pub edits: Vec<NoteEdit>, pub select: Option<Vec<NoteKey>>, pub hovered_bar: Option<u32> }`.

Gesture rules (from the spec): a drag starting on an empty cell draws a translucent box and, on release, sets `select = Some(notes_in_box(..))`; a drag starting on a selected note's body emits `BeginSelectionDrag`, then `MoveSelection` with deltas from the press cell whenever they change, then `EndSelectionDrag` on release; a drag on an unselected note keeps today's single-note move or resize and sets `select = Some(vec![])`; a click on an empty cell while something is selected sets `select = Some(vec![])` and adds no note. Right-click and Cmd-click delete as today. Selected notes get a bright outline (keep the orange/red fill).

- [ ] **Step 1: Write the failing tests.**

`grid_geom.rs`:
```rust
#[test]
fn bar_at_maps_x_to_bars() {
    let g = GridGeom { rect: Rect::from_min_max((0.0, 0.0).into(), (320.0, 80.0).into()), cols: 32, rows: 8 };
    assert_eq!(g.bar_at(5.0), Some(0));
    assert_eq!(g.bar_at(165.0), Some(1));
    assert_eq!(g.bar_at(400.0), None);
    assert_eq!(g.bar_at(-1.0), None);
}
```
`note_grid.rs` (same geometry as `hit_test_finds_body_edge_and_empty`: 10 px per step and per row, top pitch 83):
```rust
#[test]
fn box_selects_notes_it_touches_and_ignores_off_screen_ones() {
    let g = GridGeom { rect: egui::Rect::from_min_max((0.0, 0.0).into(), (320.0, 360.0).into()), cols: 32, rows: 36 };
    let notes = [
        Note { start: 48, len: 48, pitch: 83, velocity: 0.8 },  // x 20–40, row 0
        Note { start: 240, len: 24, pitch: 80, velocity: 0.8 }, // x 100–110, row 3
        Note { start: 0, len: 24, pitch: 90, velocity: 0.8 },   // above the visible rows
        Note { start: 0, len: 24, pitch: 40, velocity: 0.8 },   // below them
    ];
    let small = egui::Rect::from_min_max((15.0, 0.0).into(), (25.0, 5.0).into());
    assert_eq!(notes_in_box(&g, 83, &notes, small), [(48, 83)]);
    assert_eq!(notes_in_box(&g, 83, &notes, g.rect), [(48, 83), (240, 80)]);
}
```

- [ ] **Step 2: Run them.** `cargo test --lib` — Expected: compile errors; with `todo!()` stubs, the two tests FAIL.

- [ ] **Step 3: Implement** `bar_at`, `notes_in_box`, `bar_strip`, the note-grid gestures and drawing, and wire them in `app.rs` for synth tracks: draw the strip, then the grid; send `clicked` to `click_bar`, `select` to `select_keys`, each edit to `apply_note_edit`; set `session.paste_bar = strip.hovered_bar.or(grid.hovered_bar)` every frame. Pass `session.has_clipboard()` as `paste_target`.

- [ ] **Step 4: Run them.** `cargo test --lib` — Expected: all pass. `cargo build --release --all-targets` — Expected: zero warnings.

- [ ] **Step 5: Commit.** `git commit -am "feat: box and bar selection on the note grid"` (with the attribution line).

---

### Task 5: Drum grid selection and a visual check

**Files:**
- Modify: `src/ui/drum_grid.rs`, `src/ui/app.rs`, `src/ui/snapshot.rs`

**Interfaces:**
- Consumes: Task 4's `bar_strip`, `GridGeom::bar_at`; Task 3's `Session` methods.
- Produces:
  - `pub fn hits_in_box(geom: &GridGeom, notes: &[Note], area: Rect) -> Vec<NoteKey>` in `drum_grid.rs`: keys of hits whose cell (column `start / TICKS_PER_STEP`, row = pitch) intersects `area`.
  - `drum_grid` takes `selected: &[NoteKey]`, senses click and drag, and returns `DrumGridOutput { pub clicked: Option<(u32, u8)>, pub select: Option<Vec<NoteKey>>, pub hovered_bar: Option<u32> }`. A drag starting anywhere draws a box and on release sets `select`; a click while something is selected sets `select = Some(vec![])` instead of `clicked`. Selected hits get a bright outline.
  - Snapshot dev hook `GROOVEBOX_SNAPSHOT_SELECT_BAR=<n>` (1-based): after the snapshot project is set up, `session.click_bar(n - 1, false)`, so the selected look can be checked without input.

- [ ] **Step 1: Write the failing test** in `drum_grid.rs`:
```rust
#[test]
fn box_selects_the_hits_whose_cells_it_touches() {
    let g = GridGeom { rect: Rect::from_min_max((0.0, 0.0).into(), (160.0, 80.0).into()), cols: 16, rows: 8 };
    let hit = |start, pitch| Note { start, len: 24, pitch, velocity: 0.8 };
    let notes = [hit(0, 0), hit(30, 2), hit(120, 7)]; // 30 is off the grid: drawn in step 1
    let area = Rect::from_min_max((5.0, 15.0).into(), (15.0, 25.0).into());
    assert_eq!(hits_in_box(&g, &notes, area), [(30, 2)]);
}
```

- [ ] **Step 2: Run it.** `cargo test --lib box_selects_the_hits` — Expected: compile error; with a `todo!()` stub, FAIL.

- [ ] **Step 3: Implement** `hits_in_box`, the drum-grid gestures and drawing, the strip above the drum grid (label width 84), the `app.rs` wiring as in Task 4, and the snapshot hook.

- [ ] **Step 4: Run it.** `cargo test --lib` — Expected: all pass. `cargo build --release --all-targets` — Expected: zero warnings.

- [ ] **Step 5: Check by snapshot.** Make a project with notes in bar 1 on Lead and Drums (e.g. scratchpad `sel.groove`), then for track 2 and track 4 run `GROOVEBOX_SNAPSHOT=<scratch>/sel-<t>.bmp GROOVEBOX_SNAPSHOT_TRACK=<t> GROOVEBOX_SNAPSHOT_OPEN=<scratch>/sel.groove GROOVEBOX_SNAPSHOT_SELECT_BAR=1 target/release/groovebox` (zsh: use explicit variables, not `set -- $spec`). Convert with `sips -s format png` and look. Expected: a bar strip above each grid with numbers lined up over the bar lines, bar 1 highlighted, bar-1 notes and hits outlined as selected, Solo buttons beside each M.

- [ ] **Step 6: Commit.** `git commit -am "feat: box and bar selection on the drum grid"` (with the attribution line).
