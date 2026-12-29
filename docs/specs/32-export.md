# S32 Export a heading as Markdown or PDF

Status: **Done** (inbox `~/Notes/blossom.org`, 2026-12-29).

## Goal
Share a note or a task with someone who doesn't use Org.

## Requirements
- R1 **Export…** in a heading's right-click menu and in the note's toolbar offers Markdown and PDF, then asks where to save. The heading goes with everything under it.
- R2 Markdown: headings from level 1, lists, checkboxes, tables, code with its language, quotes, links and emphasis. Keyword, tags, Scheduled and Deadline are one line under the title. Drawers are left out.
- R3 Markdown's pictures are copied to a folder beside the file (`note.md`, `note-files/`) and linked relatively. Without pictures there is no folder.
- R4 PDF: A4 pages with the same content, pictures and diagrams included, clickable links, selectable text. Cyrillic and Chinese are drawn with installed fonts that have them.
- R5 Exporting never changes the note. An existing file is replaced only after the file picker's own question; a failed export leaves no half-written file.
- R6 The message line says where the file went, with **Show in folder**.

## Design
- PDF uses `krilla` (approved by the user, 2026-12-29).

## Tasks
- [x] Markdown of a subtree, pictures → R1–R3, R5, R6
- [x] PDF → R4, R5

## Decisions
- 2026-12-29 (user): `krilla` may be added.
- The format is chosen from a small menu at the pointer, then the system's file picker opens.
- Dates are written in words ("Tue 5 Jan 2027, 10:00, every week"). Links to files on this computer stay their words; web and mail links work.
- Pictures already in `note-files/` are never replaced: the same picture is used again, another one of that name gets a number.
- PDF text uses the note's font from Settings. Pictures are kept to about 300 dots an inch, so photos don't make a huge file.
- 2026-12-29 (0.6.2): on a computer with no fonts installed, exporting a PDF says so instead of crashing.
