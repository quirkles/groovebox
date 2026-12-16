# Select, copy, paste and delete, plus Solo — design

Date: 2026-12-16 · Status: draft for Alex's approval

## Intent

Alex makes loops in the groovebox and wants two things the grids can't do yet:

- **Bulk-delete notes**: get rid of a bunch of notes at once instead of right-clicking each one.
- **Copy bars**: copy a bar (or several) into other bars, for example to repeat bar 1 in bar 3, or to copy a bassline's bar to the lead.

He asked for normal software conventions: drag a box to select, Cmd+C / Cmd+V to copy and paste, Delete to remove. He also asked for more control over each track than Mute; he agreed to **Solo**.

He is a novice. Behaviour should be what someone who has used any piano roll, spreadsheet or file manager would expect, with nothing surprising.

## Goals

1. Select notes on the note grid, and hits on the drum grid, by dragging a box.
2. Select whole bars with one click on a bar-number strip above each grid, including notes outside the octaves on screen.
3. Delete, cut, copy and paste the selection with the standard shortcuts. Paste into another track of the same kind.
4. Move a selection on the note grid by dragging any selected note.
5. A Solo button on each track.
6. Every edit undoes with a single Cmd+Z.

## Non-goals

- Resizing several notes at once. Dragging a note's right edge still resizes just that note.
- Dragging on the drum grid. It has never had dragging; positioning there is done by pasting into a bar.
- Copying between the drum track and a synth track.
- The system clipboard. Copy and paste stay inside the app, and the clipboard is not saved in project files.
- Duplicate (Cmd+D), nudging with arrow keys, and selecting with Shift-click on single notes.
- Changes to scale snapping or row shading. Alex looked at both and is happy with them as they are.
- A volume control in the track list (each track already has Volume on its Sound page).

## Anti-goals (failures even if it technically works)

- With nothing selected, clicking the grids must work exactly as today: click an empty cell to add a note, right-click or Cmd-click to delete, drag a note to move it, drag its right edge to resize, click a drum cell to toggle it.
- No gesture deletes or changes a note the person didn't select. In particular, a box selection never touches notes outside the box, including notes in octaves that aren't on screen. The one exception is a pasted or moved note landing on exactly the same step and pitch as an existing note: it replaces that note, because a pattern can't hold two notes there, and moving a single note onto another already does this today. *(My call.)*
- A paste never lands somewhere the person can't predict. "Point at a bar, press Cmd+V" is the whole rule.

## Approaches considered

- **A. Selection box only.** Simple and standard, but the note grid shows only three octaves (36 rows). Copying a bar means dragging across the full height, and notes in other octaves get left behind.
- **B. Selection box plus clickable bar numbers (chosen).** Everything in A, plus a strip of bar numbers above each grid; clicking a number selects everything in that bar at any pitch. The box covers bulk deleting, and the strip makes "copy this bar" one click with nothing missed. Alex chose B.

## How it behaves

### The bar strip

- A thin strip above the note grid and above the drum grid, with one number per bar of the loop (1, 1–2 or 1–4, following the loop length), lined up with the bars below it.
- Click a number to select everything in that bar (replacing the current selection). Shift-click a number to add that bar to the selection, or take it out if it's already selected.
- Selected bars are highlighted in the strip.
- While something is on the clipboard, the bar under the mouse pointer is faintly highlighted in the strip, to show where Cmd+V would paste. *(Builder's call how it looks.)*

### Selecting

- **Box:** on the note grid, a drag that starts on an empty spot draws a translucent box. When the drag ends, every note the box touches is selected (replacing the current selection). On the drum grid, a drag that starts anywhere draws a box, and the hits it touches are selected. A drag that ends without touching anything clears the selection.
- **Click or drag:** egui's own rule decides which a press is: if the pointer moves more than a few pixels before release it's a drag, otherwise a click. Clicks act on release, as they do today, so a press that turns into a drag never adds a note or toggles a drum cell. *(My call.)*
- **Bars:** see the bar strip above. A bar selection takes in every note that **starts** in the bar, at any pitch, whether or not it's on screen.
- **Cmd+A** selects all bars of the selected track.
- **Esc** clears the selection.
- **Clicking an empty spot while something is selected** clears the selection, and that click does not add a note or toggle a drum cell. With nothing selected, clicks behave as today.
- Selected notes and hits are drawn clearly differently from unselected ones (for example a bright outline or lighter fill). Out-of-key notes keep their red colour, with the same selected marking.
- The selection belongs to the track on screen. It is cleared when switching tracks, by undo and redo, by changing loop length, by Clear track, and by opening a project.

### Acting on the selection

- **Delete or Backspace** deletes the selected notes. For a bar selection that empties those bars; nothing shifts.
- **Cmd+C** copies the selection to the clipboard. **Cmd+X** copies, then deletes.
- **Cmd+V** pastes at the bar under the mouse pointer (over the grid or the bar strip). Each note lands at the same position within its bar as where it was copied from: a note on beat 2 of bar 1, pasted at bar 3, lands on beat 2 of bar 3. A copy spanning several bars keeps its bars in order from the bar pointed at.
  - If the pointer isn't over the grid or strip, Cmd+V pastes into the same bar(s) the notes were copied from. This is what makes "copy bar 1 of Lead, switch to Bass, paste" work without aiming. *(My call.)*
  - **Whole bars replace:** if the clipboard came from a bar selection (bar strip or Cmd+A), the notes in the destination bars are removed first, then the copied notes go in. An empty copied bar therefore clears its destination.
  - **Box copies add:** if the clipboard came from a box, the copied notes are added alongside what's there. A pasted note with the same start and pitch as an existing one replaces it (as adding a note does today).
  - Anything that would land past the end of the loop is dropped; a note that would run past the end is shortened to fit.
  - After pasting, the pasted notes become the selection, so they can be dragged straight away (note grid) or deleted.
- **Paste into another track:** the clipboard survives switching tracks, and opening another project, so a bar can be copied between projects. Synth notes paste into Chords, Lead or Bass; drum hits paste into Drums only. Pasting the wrong kind, or with an empty clipboard, does nothing. *(My call.)*
- **Moving (note grid only):** dragging any selected note moves the whole selection by the same number of steps and semitones, snapped to steps as single-note moves are today. The move stops at the loop's edges and the ends of the pitch range rather than pushing any note off. One drag is one undo step. Dragging an unselected note keeps today's single-note behaviour and clears the selection.
- **Undo:** each delete, cut, paste and drag is one undo step, using the existing whole-pattern history.

### Shortcuts

| Key | Does |
|---|---|
| Cmd+A | Select all bars of this track |
| Cmd+C / Cmd+X / Cmd+V | Copy / cut / paste |
| Delete or Backspace | Delete the selection |
| Esc | Clear the selection |

None of these clash with the note keys: Cmd+A is checked before the plain A key, and C, X, V, Delete, Backspace and Esc aren't note keys (X is octave-up only without Cmd).

### Solo

- Each track row in the left panel gets an **S** button next to **M**, with a hover hint ("Solo: hear only soloed tracks").
- Any number of tracks can be soloed. While at least one is soloed, only soloed tracks are heard; the others behave exactly as if muted (no notes scheduled, live playing on them is silent, the same as Mute today).
- Mute wins: a track that is both soloed and muted stays silent.
- Solo is saved in the project file like Mute. Old files load with no tracks soloed.
- No keyboard shortcut. *(My call; Shift+number stays Mute.)*

## Constraints

- Rust, egui/eframe 0.38. All editing happens on the UI thread through the session; the audio thread's rules (no allocating, freeing or locking) are unchanged.
- Undo uses the existing whole-pattern snapshots in `src/project/history.rs`; follow the existing pattern of resetting the recorder's checkpoint after an edit.
- Timing is 96 ticks per quarter note, 16 steps and 384 ticks per bar. Loops are 1, 2 or 4 bars. Drum hits are notes whose pitch is the drum number (0–7), one step long.
- The note grid shows 36 rows starting at the selected track's octave; notes outside them exist but aren't drawn.
- Old project files must still open; new fields default sensibly.
- The GUI must not be launched normally for checks (it grabs keyboard focus); use the snapshot hook.
- Test-first, as for earlier work. Logic (selection hit-testing, clipboard positions, paste rules, solo audibility) should be testable without the GUI.

## Left to the builder

- Where selection and clipboard state live and how the hovered bar reaches the paste action.
- Exact colours and the look of the box, the strip and selected notes, within the existing visual style.
- The strip's height and font.
