# S13 New items go to the chosen file; moving items between files

Status: **Done** (from inbox, 2026-11-27; R1–R9 built 2026-11-27, R10 2026-11-28). Builds on [S07](07-capture-refile-archive.md) and [S04](04-app-shell.md).

## Goal
One file per project or topic is how Blossom expects you to organise notes (S04). So a new item goes into the file you're looking at, not always into the inbox, and an item can be moved to another file by dragging it or from its menu.

## Requirements
### New items
- R1 WHEN a file is open THEN Capture's built-in **Note** and **TODO** templates file the entry at the bottom of that file. With no file open they use the inbox, as now.
- R2 A template from `config.toml` that names its own `file` keeps it (a journal still goes to `journal.org`). A configured template without `file` follows R1 when its target is the top or bottom of the file; one that targets a heading or a date tree stays in the inbox, since its heading lives there.
- R3 The capture header says where the entry goes (`New entry → work.org, at the end`) and has a file picker, so the destination can be changed before saving, to any file in the sidebar or the inbox.
- R4 `blsm capture` is unchanged: no file is "open" on the command line, so it still uses the inbox unless the template says otherwise.

### Moving items
- R5 The read view's "Refile…" button becomes **Move to…** with a hint: *"Move this heading and everything under it to another file or under another heading"*. It opens the existing picker (file top level or any heading, with a filter), titled `Move “Title” to…`.
- R6 Dragging a heading in the outline and dropping it on a file in the sidebar moves it (with its subtree) to the end of that file at top level. While dragging, a small label with the heading's title follows the pointer, and the file under it is highlighted when a drop there would work. Dropping anywhere else, or pressing Esc, cancels.
- R7 A drag starts only after the pointer moves 6 px with the button held, so clicking a heading still just selects it.
- R8 Dropping on the heading's own file does nothing (no message). Dropping into a file that changed on disk and can't be merged is refused with a message, as refile is now.
- R9 Every move can be undone from the message line (S12; the notice bar until S12 lands), exactly like refile.
- R10 Dragging a heading onto another heading of the same file in the outline moves it under that heading (as its last child, with its subtree). The heading under the pointer is highlighted like a file is (R6), and the floating label reads `Title → under Target`. A heading can't be dropped on itself or on a heading under it: nothing is highlighted there and a release does nothing. The move can be undone like any other (R9).

## Design
- R1/R2: `blossom_vault::config::Template` has `follows_open_file` (built-in Note and TODO; configured templates with no `file` and a top/bottom target). `CaptureEditor` keeps the destination in `file`, set from the template and the open file when a template is chosen; `Op::Capture` takes it.
- R3: the capture header reads `New entry in [work.org ▾] · bottom of file`, a `pick_list` of the vault's files (sidebar order; the inbox added when missing). The choice is kept until another template is chosen. The shortcut text moved into hover hints on Save and Discard, so the header fits.
- R5: rename only; `StartRefile` and the picker stay. Hints use `app::with_hint` (the shared hint style, 0.5 s delay); the read view's other buttons got hints too (S14 R3). The vault's result message now says "Moved to x.org" / "Moved under Title" (`blsm refile` prints the same).
- R6/R7: iced 0.14 has no drag-and-drop between widgets, so the app tracks it: `mouse_area` on outline rows sends `DragStart(index)` on press; a window-wide `event::listen` for cursor moves/releases while a drag is pending; `mouse_area::on_enter`/`on_exit` on sidebar rows record the hovered file; release over a file sends `Op::Refile { to: RefileTarget { path, heading: None } }`. The floating label is the top layer of a `stack` that always wraps the window (an empty layer when not dragging), so starting a drag doesn't change the widget tree, which would reset scroll positions and focus. The text editor sits in the bottom layer and draws normally (checked by screenshot with tiny-skia; S07's problem was an editor in an upper layer). Drags don't start while editing, capturing or drawing. Logic in `drag.rs` (`Drag`, `hover`), wiring in `App::on_pointer`; the drop target gets `style::drop_target` (accent outline).
- R10: outline rows already report `HoverHeading` on enter and leave. `Drag::under(hovered, own_subtree)` gives the heading a release drops under (active, not the heading itself, not in `Document::descendants`); `App::on_pointer` prefers a hovered file, then a hovered heading, and sends `Op::Refile { under: Some(..) }` to the same file. The vault's same-file refile (`Document::refile`) already re-levels the subtree. A thin line between rows was the first idea; highlighting the target row matches the file drop and needs no extra layout, so the spec was changed to that.

## Tasks
- [x] Capture follows the open file; `follows_open_file`; header file picker; tests (`config::tests::capture_templates`, `app::tests::capture_files_into_the_open_file`) → R1–R4
- [x] "Refile…" → "Move to…" with hint and picker title → R5
- [x] Drag a heading onto a sidebar file: threshold, label, highlight, drop, Esc; tests (`drag::tests`, `app::tests::dragging_a_heading_onto_a_file_moves_it`) → R6–R9
- [x] Drop onto another heading: highlight, label, refuse own subtree; tests (`drag::tests::drops_under_another_heading_only`, `app::tests::dragging_a_heading_onto_a_heading_nests_it`) → R10

## Open questions
None.

## Decisions
- 2026-11-27 (inbox): new items go to the file selected in the sidebar; items move between files by drag and drop and from a menu next to Edit.
- 2026-11-27 (user): a new item goes into the file open in the sidebar (for example `blossom.org`), at its end, as built.
