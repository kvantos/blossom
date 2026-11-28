# S19 Right-click menus

Status: **Done; review fixes open** (user, 2026-11-27; built 2026-11-28). From [S17](17-ux-review.md) R15.

## Goal
The actions for a heading or a file are where the pointer already is: right-click it. Files can be renamed, moved and deleted without another program.

## Requirements
- R1 Right-clicking a heading in the outline opens a menu at the pointer: **Edit**, **Move to…**, **Mark done** (or **Mark not done**; only for headings with a TODO keyword), **Archive**, **Delete**. Each does the same as its button or key and can be undone.
- R2 Right-clicking a file in the sidebar opens: **Rename…**, **Move to folder…**, **Show in file manager**, **Delete**.
- R3 Rename and Move to folder edit the path in place in the sidebar (the same checks as "New file": no `..`, no hidden names, no clash in any letter case). Links to the file from other notes are not changed; the message says so: *"Renamed work.org to projects.org. 3 links to it in other notes still say work.org."*
- R4 Delete moves the file to the system trash (freedesktop trash on Linux, Finder's Trash on macOS). When there is no trash it deletes nothing and says so, rather than deleting for good (*changed 2026-11-28: safer than asking first*). Undo restores a trashed file.
- R5 Esc, a click elsewhere, or choosing an item closes the menu. ↑/↓ and Enter work in it. The menu also opens with the Menu key or Shift+F10 on the selected heading or file.
- R6 A file with unsaved edits or a save conflict can't be renamed, moved or deleted until saved; the item is greyed out with a hint saying why.

## Design
- iced has no context menu: a right press sets `ContextMenu { target, at }`, drawn in the window's top `stack` layer (the one S13's drag label uses), closed on any press outside it.
- File operations go through the worker as `Op::RenameFile { from, to }` and `Op::DeleteFile(path)`, returning `Change`s for Undo like the others. Rename writes the new file first, then removes the old one, so a crash leaves both rather than neither.
- Trash: the `trash` crate (approved by the user, 2026-11-27).

### From the UX review (2026-11-28, [review](../reviews/2026-11-28-ux.md))
- R7 *(UX review F22)* Delete comes last, after a divider, in the danger colour.

## Tasks
- [x] Menu in the top layer at the pointer, kept inside the window; ↑/↓/Tab, Enter, Esc; a press outside closes it; Shift+F10 or the Menu key opens it on the selected heading (`menu.rs`, `App::menu_key`) → R5
- [x] Heading menu: Edit, Move to…, Mark done / Mark not done (headings with a keyword), Archive, Delete (an edit of the file, so the note's Undo brings it back) → R1
- [x] File menu: Rename… (the folder stays, the name is typed in place), Move to folder… (the whole path is typed), Show in file manager, Delete → R2
- [x] `Vault::rename_file` (new file written before the old one goes; Undo puts it back) and the link count in the message → R3
- [x] `Vault::trash_file` with the `trash` crate (freedesktop feature only) → R4
- [x] Items greyed out with the reason while the file has unsaved or conflicting edits → R6
- [x] Tests: `menu::tests`, vault `files_rename_and_come_back`, `a_removed_file_is_written_back_by_undo`, the ignored `trash_file_uses_the_system_trash` (run once with HOME and XDG_DATA_HOME in a scratch folder: passed), app `right_click_menus_on_headings`, `right_click_menus_on_files`. Screenshot hook `BLOSSOM_SCREENSHOT_MENU=heading|file`.
- [ ] UX review fix → R7

## As built (2026-11-28)
- `ops::Change` gained `removed`: the operation removed the file (renamed it away, or trashed it). Undo writes `before` back, and only if nothing has taken that path since. Undoing a trash writes the text back; the copy stays in the trash.
- The pointer's position is only tracked while it is over the outline or the sidebar, or during a drag or resize, so the app isn't re-drawn on every mouse move elsewhere. The menu opens where it last was.
- Renaming the open file opens it under its new name. The link count is rough: it counts `[[file:…]]` links in other notes that end in the old file name.
- Dependency: `trash` 5 with only its `freedesktop` feature (adds libc, scopeguard, urlencoding, once_cell, log).

## Open questions
None.

## Decisions
- 2026-11-27 (user): yes to right-click menus; the `trash` crate may be added.
