# S05 Note editor

Status: **Done** (0.1.0–0.3.0). Follow-up work: [S14](14-editor-toolbar-and-metadata.md).

## Goal
Edit any heading's section in place with org highlighting, autosave, undo, Emacs keys and a formatting toolbar, without ever losing an edit to a conflict.

## Requirements
- R1 Edit (Ctrl+Shift+E / Cmd+E) opens the selected heading's own section; every keystroke updates the outline live.
- R2 Edits are saved automatically after a short pause and on close; a file changed elsewhere is merged when possible, otherwise the user chooses "Keep mine" or "Use the disk version".
- R3 Undo/redo per open file.
- R4 A metadata panel sets keyword, priority, tags, SCHEDULED and DEADLINE.
- R5 Lists continue on Enter.
- R6 Emacs keys (on by default, a setting turns them off); app shortcuts use Ctrl+Shift on Linux so plain Ctrl keys belong to the editor.
- R7 A formatting toolbar toggles bold, italic, underline, strikethrough, code, link, list, checkbox and case.

## Tasks
- [x] `text_editor` with org highlighter; per-heading section editing.
- [x] Metadata panel, list continuation, autosave with stale guard, undo.
- [x] Native folder picker (e.g. `rfd`) on the welcome screen and as an "Open vault…" action.

- [x] Emacs keys in the editor: C-f/b/n/p, C-a/e, M-f/b, C-d, M-d, M-DEL, C-k (kills the rest of the line; a second C-k in a row adds to the same kill), C-y (yanks the last kill), M-</M->. A Settings switch turns them off, on by default.
- [x] App actions move to Ctrl+Shift on Linux so plain Ctrl keys belong to the editor (user 2026-11-26): Capture Ctrl+Shift+N, Edit Ctrl+Shift+E, Open folder Ctrl+Shift+O, paste image Ctrl+Shift+V; Agenda Ctrl+Shift+A and Search Ctrl+Shift+F stay as they are; redo becomes Ctrl+Shift+Z (C-y is yank). macOS keeps Cmd, which doesn't clash.

- [x] Formatting toolbar above the note editor (user 2026-11-27): Bold `*`, Italic `/`, Underline `_`, Strikethrough `+`, Code `~`, Link `[[url][text]]` (the URL part selected to type), list `- ` and checkbox `- [ ] ` for the selected lines, UPPERCASE, lowercase. Wrap buttons toggle (already wrapped: the markers go); with nothing selected they insert the pair with the cursor between. Lists toggle too.

## Design

Notes from Phase 4:
- Section editing: "Edit" (or Ctrl/Cmd+E) opens iced's `text_editor` on the selected heading's own section (heading line, metadata, body; children keep their own sections) or on the top of the file (keywords, file drawer, intro; also how an empty file is started). Every keystroke splices the editor text into the working document (`Document::replace_range`), so the outline updates live; a section that has text after it always keeps its final line break, so the next heading can't join its last line. Esc or Done leaves the editor.
- Highlighting: `blossom_core::highlight` is a line scanner (state carried line to line: inside a block or a drawer) for headings, keywords, priority, tags, planning, timestamps, drawers, `#+` lines, comments, bullets, checkboxes, emphasis and links; the app adapts it to iced's `Highlighter`.
- Metadata panel (read and edit view): keyword and priority pickers, tags, SCHEDULED and DEADLINE fields (`2026-11-24`, `2026-11-24 09:30`, `today`, `tomorrow`, `+3d`, `+2w` or an org timestamp; × clears). Keyword changes use `change_keyword`, so DONE sets CLOSED and repeaters advance. Read-view checkboxes now toggle.
- List continuation (`blossom_core::editing::continue_list`): Enter at the end of a list item starts the next one (same indent and bullet, numbers count up, an empty `[ ]` if the item had a checkbox); Enter on an empty item removes its bullet.
- Undo/redo (Ctrl/Cmd+Z, Ctrl/Cmd+Shift+Z or Ctrl+Y, and buttons) per open file, up to 200 steps of whole-text snapshots; keystrokes less than 1 s apart are one step. An outside change clears the history (stepping back would silently revert the other program's edit).
- Autosave: the UI sends the full text after every change; the worker writes it once typing pauses for 0.7 s, with the vault's stale-write guard, and flushes on close (the window waits for it) and when another vault is opened. A save refused as stale, or an outside change while edits are unsaved, is merged with `blossom_core::editing::merge3` when the two sides changed different lines; otherwise a banner offers "Keep mine" or "Use the disk version" (the dropped edits stay one Undo away). Closing with an unresolved conflict asks once. Unsaved text of a file you moved away from is kept and shown again when you come back.
- `Document` and the fork's `Org` are now `Clone` (fork patch 6), so edits splice a copy instead of re-parsing.
- Folder picker: `rfd` 0.18 with its default XDG portal backend (no GTK or other system libraries on Linux). "Choose folder…" on the welcome screen, "Open…" above the notebooks tree, Ctrl/Cmd+O. The typed path stays as a fallback when no portal is running.
- The welcome screen's path field starts as `~/Notes`; if the typed folder doesn't exist, the button reads "Create and open" with a hint below, and opening creates it (`create_dir_all`). Some portal file choosers (e.g. COSMIC's) have no "New folder" button. *(Added 2026-11-24 at the user's request.)*
- New dependencies: `rfd`; iced's `advanced` feature (for the `Highlighter` trait).
- Screenshot hook: `BLOSSOM_SCREENSHOT_EDIT=1` opens the editor first. The GPU renderer's window screenshot leaves the editor's text out, so capture the editor with `ICED_BACKEND=tiny-skia`.

- Emacs keys (`editor::emacs`, `App::kill_or_yank`): checked before iced's own bindings, in the section editor (the capture panel goes when capture moves to the editor). A key counts by the letter typed when that is ASCII (Dvorak), else by its place on a US keyboard (a Russian layout, macOS Option typing ƒ). C is Control on macOS too, so Cmd keeps its keys; M is Alt/Option. C-k, M-d and M-DEL kill into one kill ring (kept in the app, not the system clipboard); kills in a row add up (M-DEL's in front), anything else in the editor ends the run; C-y inserts it. A word kill that only reaches spaces goes on to the next word, as in Emacs. With the keys on, C-y yanks and redo is Ctrl+Shift+Z; off, everything is as before (C-a selects all, C-y redoes).
- Ctrl+Shift shortcuts (`keys.rs`): one table maps a key press to an app action per platform, and the top bar's hints come from it. The editor lets the app's keys through (except undo, redo and paste, which are its own), so Agenda, Search, Capture, Open folder, Settings and the sidebar work while editing too; before, no app key did. Ctrl+Shift+V in the editor pastes like Ctrl+V (an image if the clipboard holds one). Outside the editor Ctrl+Y still redoes. Keys count by the letter typed, or its place on a US keyboard (Russian layout). The README lists them.

- Formatting toolbar (`format.rs`): above the section editor and capture's editor, with hints on hover. Markers inside the selection or just around it count as wrapped. The selection stays on the text (one-line selections), so a second press undoes it. Link: words become `[[https://][words]]` with `https://` selected to type over; a selected address becomes `[[address]]` (no description needed; org shows the address); a selected link becomes its text again; nothing selected gives `[[https://][link]]`. Lists and checkboxes use the lines the selection touches (a selection ending at a line's start leaves that line), skip empty lines, keep indentation, and turn bullets into checkboxes or back; all lines already in that form lose it. Case buttons need a selection. Each press is one undo step; the focus goes back to the editor. No keyboard shortcuts: Ctrl+B/I/U clash with the Emacs keys.
