# S21 Heading list: sort, filter, Note and Journal labels

Status: **Agreed** (inbox `~/Notes/blossom.org`, 2026-11-30).

## Goal
See at a glance what you're working on, what's next and what's done, and tell notes and journal entries from tasks.

## Requirements
- R1 A **Sort** menu above the heading list: *File order* (default, as now), *By deadline*, *By scheduled date*, *By status*. Sorting changes only the view, never the file. The choice is remembered per file in `state.toml`.
- R2 *By status* puts in-progress items first (`IN-PROGRESS` by default; config `[headings] in_progress = ["IN-PROGRESS"]`), then open TODOs by scheduled date and then deadline, then notes, and done items (`DONE`, `CANCELLED`) at the bottom, dimmed. The order of active keywords comes from the configured TODO sequence (S06), so it works with your own keywords.
- R3 *By deadline* and *By scheduled date*: earliest first; overdue items first, in the danger colour; items without that date come after the dated ones, in file order.
- R4 A **Filter** row of status chips (`All`, `In progress`, `TODO`, `Done`, `Notes`), multi-select. With a filter on, child headings that don't match are hidden, and a matching child still shows its parent's path as a faint breadcrumb.
- R5 Sorted or filtered, the list is flat (each heading with its path); in File order it is the tree as now. Drag-to-nest (S13 R10) works only in File order. In other orders the drag handle is hidden and its hint says why.
- R6 Headings without a TODO keyword show a **Note** label in the place where a task shows its keyword, in a quiet colour. Journal entries show **Journal**: a heading under a date-tree heading (`* 2026-11-30 Monday` → its children), or one whose first line under the title is a timestamp (`[2026-11-30 Mon 10:15]`). Org has no journal type, so this follows how date logs are captured (*user, 2026-11-30*).
- R7 Sort and filter also apply to the search results list (S16).

## Design
- The flat list is built from the parsed `Document` headings (`outline.rs`), with a comparator per mode. File order stays the tree.
- Status classes come from `blossom_core::keywords`: in progress (`in_progress`, default `IN-PROGRESS`), todo, done, none. Journal detection is a `blossom_core` function with tests for both rules.
- Labels reuse the keyword chip's style with `theme.palette().text` at 60 % for Note and an accent tint for Journal.

## Tasks
- [ ] Sort modes and comparator, with unit tests per mode → R1–R3
- [ ] Filter chips and the flat list with breadcrumbs → R4, R5
- [ ] Note/Journal labels → R6
- [ ] The same in search results → R7
- [ ] Walkthrough and screenshots (S17)

## Decisions
- 2026-11-30 (user): a journal entry is a heading under a date heading, or one starting with a timestamp; "in progress" is `IN-PROGRESS`; Notes come above done items in *By status* (the default proposed, not objected to).
