# S27 Select and copy text in note view

Status: **Done** (inbox `~/Notes/blossom.org`, 2026-12-29).

## Goal
Copy a command, a sentence or a whole note without opening the editor.

## Requirements
- R1 Dragging over a note's text selects it, across paragraphs, list items, quotes, tables and code blocks. A double click selects a word, a triple click the paragraph.
- R2 Ctrl+C (Cmd+C on macOS) copies the selection as plain text; Ctrl+A (Cmd+A) selects the whole note. Neither changes anything while an editor or a text field has the focus.
- R3 A right click in the text offers **Copy**, **Copy with formatting** and **Select all**. The first two are greyed out with a reason when nothing is selected.
- R4 **Copy with formatting** puts HTML and plain text on the clipboard, so bold, italic, lists, links, tables and code survive in an email. **Copy** stays plain, so a command pastes into a terminal as it is.
- R5 Links and checkboxes still work: a click without a drag does what it did. Choosing another heading clears the selection.
- R6 Plain text keeps the look of the note: a line per paragraph, bullets and numbers in front of items, tabs between a table's cells, code exactly as written.

## Design
- iced 0.14 has no selectable read-only text. A widget of our own (`select.rs`) draws a paragraph like `rich_text` does and uses `Paragraph::hit_test` for the position under the pointer.

- The app keeps the selection as two places (which piece of text, which byte). While dragging, pieces above and below the pointer report too, so the selection follows into gaps between paragraphs.
- The heading's title is not part of the selectable text.

## Tasks
- [x] Try-out: the selectable paragraph widget (`select.rs`; tests `links_open_on_a_click_and_select_on_a_drag`, `places_count_lines_and_wide_characters`) → R1, R5
- [x] Selection across blocks, keys (tests `a_drag_runs_over_paragraphs_in_any_order`, `note_text_is_selected_and_copied`) → R1, R2
- [x] Plain text and HTML of a selection (`blossom_core::share`, its tests) → R4, R6
- [x] Menu → R3

## Decisions
- 2026-12-29 (user): plan agreed.
