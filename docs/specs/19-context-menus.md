# S19 Right-click menus

Status: **Agreed** (user, 2026-11-27). From [S17](17-ux-review.md) R15.

## Goal
The actions for a heading or a file are where the pointer already is: right-click it. Files can be renamed, moved and deleted without another program.

## Requirements
- R1 Right-clicking a heading in the outline opens a menu at the pointer: **Edit**, **Move to…**, **Mark done** (or **Mark not done**; only for headings with a TODO keyword), **Archive**, **Delete**. Each does the same as its button or key and can be undone.
- R2 Right-clicking a file in the sidebar opens: **Rename…**, **Move to folder…**, **Show in file manager**, **Delete**.
- R3 Rename and Move to folder edit the path in place in the sidebar (the same checks as "New file": no `..`, no hidden names, no clash in any letter case). Links to the file from other notes are not changed; the message says so: *"Renamed work.org to projects.org. 3 links to it in other notes still say work.org."*
- R4 Delete moves the file to the system trash when there is one (freedesktop trash on Linux, Finder's Trash on macOS), otherwise asks first, as Haiku's guidelines advise for data that can't be recovered. Undo restores a trashed file.
- R5 Esc, a click elsewhere, or choosing an item closes the menu. ↑/↓ and Enter work in it. The menu also opens with the Menu key or Shift+F10 on the selected heading or file.
- R6 A file with unsaved edits or a save conflict can't be renamed, moved or deleted until saved; the item is greyed out with a hint saying why.

## Design
- iced has no context menu: a right press sets `ContextMenu { target, at }`, drawn in the window's top `stack` layer (the one S13's drag label uses), closed on any press outside it.
- File operations go through the worker as `Op::RenameFile { from, to }` and `Op::DeleteFile(path)`, returning `Change`s for Undo like the others. Rename writes the new file first, then removes the old one, so a crash leaves both rather than neither.
- Trash: the `trash` crate (approved by the user, 2026-11-27).

## Tasks
- [ ] Menu widget in the top layer, keyboard, close rules → R5
- [ ] Heading menu → R1
- [ ] Rename / Move to folder ops with Undo, link message → R2, R3, R6
- [ ] Delete to trash with Undo → R4
- [ ] Tests for the ops and the menu's keys; screenshot hook `BLOSSOM_SCREENSHOT_MENU=heading|file`

## Open questions
None.

## Decisions
- 2026-11-27 (user): yes to right-click menus; the `trash` crate may be added.
