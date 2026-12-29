# S28 Headings: add inside, reorder, recently edited

Status: **Done** (inbox `~/Notes/blossom.org`, 2026-12-29). Changes [S13](13-items-across-files.md), [S19](19-context-menus.md) and [S21](21-heading-list-sort-filter.md).

## Goal
Put a new heading where it belongs, arrange headings by hand, and find what you worked on last.

## Requirements
- R1 A heading's right-click menu has **Add subheading**: a new last child with the right number of stars, opened in the editor with the cursor after the stars. Undo removes it.
- R2 Capture's header has an **Under** field: a search over the first-level headings of the chosen file. Empty means where the template puts it (the end of the file for Note and TODO). A chosen heading gets the entry as its last child, one level deeper. Changing the file clears the field.
- R3 While dragging a heading in File order, the top quarter of another heading's row means *before it*, the bottom quarter *after it* (after its whole subtree), and the middle *inside it* (S13 R10). A line at the edge or the outline around the row shows which. The heading takes the level of the place it lands in, with its subtree.
- R4 A heading can't be dropped before, after or inside its own subtree's headings. Every move can be undone.
- R5 The Sort menu has **Recently edited**: latest first. The time is when the heading's own text (title, metadata, body, not its children's) last changed.
- R6 Edit times live in Blossom's own data on each computer, never in the notes. Changes made by other programs count too, with the file's modification time. A heading not seen changing yet takes the latest date written inside it (`CLOSED`, logbook notes, `CREATED`), else it comes last, in file order.
- R7 Deleting that data only loses the order: it is not a second copy of the notes (S00 R1).

## Design
- R5/R6: `edited.rs` keeps, per file, a hash of each heading's own text with the time it was first seen. When a file changes, headings whose hash is known keep their time and new hashes get the time of the change, so moving a heading or renaming its parent doesn't touch it.

- Text being typed that isn't saved yet counts as the latest. The first time a file is seen nothing in it counts as edited.
- The times are kept in `edited.toml` beside `state.toml`.
- Folded headings stay folded when headings are added or moved around them.

## Tasks
- [x] Add subheading (test `a_subheading_is_added_and_typed_in`) → R1
- [x] Capture under a heading (test `capture_goes_under_a_chosen_heading`) → R2
- [x] Drop before and after (tests `subtrees_move_before_and_after_headings`, `headings_are_reordered_and_put_back`, `headings_drop_before_inside_and_after_others`) → R3, R4
- [x] Edit times and the sort (`edited.rs`; test `recently_edited_headings_come_first`) → R5–R7

## Decisions
- 2026-12-29 (user): edit times are kept in Blossom's own data, not as a property in each heading.
