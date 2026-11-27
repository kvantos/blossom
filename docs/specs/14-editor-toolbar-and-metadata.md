# S14 Editor: toolbar, metadata in capture, date picker, tag chips

Status: **Agreed** (from inbox, 2026-11-27). R1 and the read view's hints (part of R3) built 2026-11-27. Builds on [S05](05-editor.md) and [S07](07-capture-refile-archive.md).

## Goal
Editing and capturing look and work the same, the buttons say what they do, and dates and tags are picked instead of typed from memory.

## Requirements
### Buttons
- R1 **Edit** is an accent-coloured (primary) button, because it is the main action. Gray (secondary) stays for the others.
- R2 The read view's actions (Undo, Redo, Diagram…, Move to…, Archive, Edit) and the formatting toolbar become **icon buttons with the label under the icon**. Icons are at least 20 px, the label 11–12 px, and each button is at least 44 px wide (easy to hit, Fitts's law). Labels are always shown on these toolbars; the top bar keeps its own "Top bar labels" setting (user, 2026-11-27).
- R3 Every one of these buttons has a hover hint that says what it does in plain words and gives its shortcut, for example *Move to… — "Move this heading and everything under it to another file or under another heading"*, *Archive — "Move this heading to the archive file (Undo brings it back)"*, *Undo — "Undo the last change to this file (Ctrl+Z)"*.
- R4 The formatting toolbar gets a **heading level** picker: `Text`, `Heading 1` … `Heading 6` for the line the cursor is on (adds, changes or removes the `*`s). *(user, 2026-11-27: this is what "headings selector" meant)* Example: with the cursor on `** Groceries`, "Heading 1" makes it `* Groceries`; "Text" makes it a plain line `Groceries`.

### Capture gets the full editing panel
- R5 Capture shows the same metadata panel as editing a heading (status/keyword, priority, tags, SCHEDULED, DEADLINE), working on the entry's first heading. Changes go into the entry's text, so what you see in the editor is what gets saved.
- R6 Capture has the formatting toolbar too (it has it already) and the heading level picker.

### Dates
- R7 Each date field has a **date picker**: a calendar button beside the field opens a month calendar (week start from the setting in S06) with ‹ › for months, Today, and an optional time field. Picking a day fills the field; the field still accepts typing (`2026-11-24`, `today`, `+3d`, …).
- R8 The × buttons beside the date fields go. A date is cleared by emptying the field (Backspace/Delete, then Enter or leaving the field) or by **No date** in the picker.
- R9 Keyboard: in the calendar, arrows move by day/week, PgUp/PgDn by month, Enter picks, Esc closes without change.

### Tags
- R10 Typing a tag and pressing Enter (or `,`, Space or Tab) turns it into a **chip**: a coloured box with the tag and a × to remove it. The cursor stays in the field for the next tag; no commas needed. Backspace in an empty field removes the last chip.
- R11 While typing, a drop-down suggests existing tags from the whole notes folder that start with (then contain) what was typed, most used first, at most 8. ↑/↓ choose, Enter or Tab takes the suggestion, Esc closes the list.
- R12 Org tag rules hold: letters, digits, `_`, `@`, `#`, `%`; other characters are refused with a short hint under the field instead of being written.

## Design
- Icons: new outline SVGs in `icons.rs` (same style as the diagram tools, S08). Button builder `icon_button(icon, label, hint, msg)` shared by the read view, the formatting toolbar and the diagram editor.
- Metadata on capture: the entry text is parsed as a `Document` after every change (it is small); the panel's edits run the same `blossom_core` edits on it and replace the capture editor's content, keeping the cursor by line.
- Date picker: our own widget, reusing the agenda's month grid code (`agenda/month.rs`), shown inline under the field (iced has no popover; same approach as the agenda's file menu). No new dependency.
- Tag suggestions: the worker already indexes tags; a new `Request::Tags` returns `(tag, count)` for the vault, cached in the app and refreshed after vault changes.

## Tasks
- [x] Edit as primary (accent colour) → R1
- [x] Hints on the read view's buttons (Undo, Redo, Diagram…, Move to…, Archive, Edit) and capture's header → R3, part
- [ ] Icon buttons with labels under them in the read view and formatting toolbar → R2, R3
- [ ] Heading level picker → R4, R6
- [ ] Metadata panel in capture → R5
- [ ] Date picker; remove ×; clear by keyboard and "No date" → R7–R9
- [ ] Tag chips, suggestions, validation → R10–R12
- [ ] Tests for the text edits (level change, tag chips → org tags, date pick → timestamp) and screenshots

## Open questions
None.

## Decisions
- 2026-11-27 (user): the top bar keeps its own style and setting; labels under icons are for the other toolbars only.
- 2026-11-27 (user): "headings selector" is a heading level picker (R4).
- 2026-11-27 (inbox): Edit gets an action colour; capture gets the full editing panel; date picker; no × buttons; tag chips with suggestions; icons with labels under them and hints.
