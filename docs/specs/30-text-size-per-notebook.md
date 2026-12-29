# S30 Text size per notebook, and larger Chinese characters

Status: **Done** (inbox `~/Notes/blossom.org`, 2026-12-29). Changes [S10](10-settings-themes.md) R5.

## Goal
Chinese notes can be read and edited comfortably without English notes becoming huge.

## Requirements
- R1 The sizes in Settings are the default. **A−** and **A+** above a note (in view and while editing) change the size for that `.org` file only, in the view and the editor alike; the size shown between them returns to the default when clicked.
- R2 The choice is kept per computer, not in the note. Renaming or moving the file in Blossom keeps it.
- R3 Settings → Appearance has **Chinese characters**: 100 % (default) to 200 %. Chinese, Japanese and Korean characters and their punctuation are drawn that much larger than the letters beside them, in the note view **and in the editor**, Capture included.
- R4 Larger characters are never cut off or drawn over the line above. The cursor and the selection stay in the right place.

## Design
- iced's editor has one size for all its text, but takes another font for part of a line. So the editor gets a copy of the installed Chinese font (the very face it already falls back to), loaded with fewer units per em: every glyph and its width come out larger. iced itself stays unchanged. The copy takes the size of the font files in memory (about 40 MB for Noto Sans CJK), and only when the setting isn't 100 %.
- The editor's lines get higher only when its text has such characters. The note view sets the size on the text itself.
- Where no font can be scaled, the editor keeps its size and a message says so.
- `state.toml`: `text_size`, pixels from the default per file; `config.toml`: `[appearance] cjk_size`.

## Tasks
- [x] Try-out: larger Chinese characters in the editor (test `the_scaled_font_draws_larger`: 150 % gives 1.5 times the width and height) → R3, R4
- [x] Size per file: state, buttons, rename (test `a_file_has_its_own_text_size`) → R1, R2
- [x] The setting, note view and editor (tests `chinese_gets_its_own_font_and_keeps_its_colour`, `lines_get_room_only_for_larger_chinese`; pictures by `snap_note_and_editor`) → R3, R4

## Decisions
- 2026-12-29 (user): the size per notebook is kept per computer.
- 2026-12-29 (user): a separate size for Chinese characters, since fonts differ in proportion, in view and editor ("editing Chinese chars you barely see is pain"); say so if it is hard.
