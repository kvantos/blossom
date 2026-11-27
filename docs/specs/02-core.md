# S02 `blossom-core`: document model and edits

Status: **Done** (0.1.0).

## Goal
Our org API on top of the fork: read a document's headings and metadata, and change them with the smallest possible text splice.

## Requirements
- R1 A `Document` gives headings (level, keyword, priority, title, tags, planning, properties, logbook, timestamps, body) and file-level data (tags, `#+KEY:` lines, file drawer, id, intro).
- R2 Timestamps parse and format Emacs-style, with repeaters, warnings/delays and ranges.
- R3 Every edit (keyword, priority, tags, dates, mark done, checkbox, property, move, promote/demote, delete, refile, insert) changes no byte outside the edited range.
- R4 `blossom-core` does no file I/O and is the only crate that imports orgize.

## Tasks
Model on Bloom's `OrgParser.kt` / `OrgMutations.kt`, built on orgize's tree.
- [x] `Document`: text, flat headings, file tags, preamble `#+KEY:` lines, file property drawer, file id, intro.
- [x] `Heading`: index, ranges, level, keyword, priority, title, tags, planning, properties (ordered), logbook, active timestamps, body range; parent/children/subtree/inherited tags.
- [x] `Timestamp`: date, times, active, repeater (`+ ++ .+`), warning/delay, range; parse and Emacs-style format.
- [x] `Keywords`: parse `"TODO NEXT | DONE CANCELLED"`, `is_done`, `next`.
- [x] Edits: set keyword/priority/tags/scheduled/deadline, mark_done (repeater + LOGBOOK), toggle_checkbox, upsert_property, move up/down, promote/demote, delete, refile, insert heading.
- [x] Unit tests per edit; lines outside the edited range unchanged. *(`tests/mutations.rs`: exact-output tests, plus a sweep running every edit on every fixture heading, checking the tree and index against a fresh parse and that no byte outside the heading changed.)*

## Design

Notes from Phase 1:
- Heading structure (start, level, keyword, priority, title, tags, subtree end) comes from orgize's tree; the metadata after the heading line uses a line scanner ported from Bloom, which also accepts Bloom's layouts (drawers in either order, a dedicated active-timestamp line above the drawers).
- Edits splice the smallest range (e.g. only the keyword), not a re-rendered heading line as Bloom does, so Emacs tag alignment survives. New lines use the file's line ending; a file without a final newline keeps it that way.
- Dates use the `chrono` crate (pure; `now` is always passed in).
- Departures from Bloom: `Keywords` without `|` makes the last keyword done-type (Emacs rule); timestamps are written with English day names regardless of locale (any day name is read).
- `Document::org()` exposes the orgize tree read-only; only tests use it now (the GUI uses `blossom_core::render`).
- Agenda occurrence logic (`occurrenceCovering`) was added in Phase 2; warning days are left for Phase 5.
