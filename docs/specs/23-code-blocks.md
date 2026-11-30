# S23 Code blocks with syntax colours

Status: **Done** (inbox `~/Notes/blossom.org`, 2026-11-30). Changes [S14](14-editor-toolbar-and-metadata.md) (toolbar).

## Goal
Write inline code as now, and multi-line code as Org source blocks shown with syntax colours.

## Requirements
- R1 The toolbar's **Code** button keeps today's behaviour for a selection inside one line (`~code~`). For a selection over several lines, or an empty line, it wraps the lines in `#+begin_src LANG … #+end_src`, with the cursor on the language.
- R2 A small menu on the button (▾) offers **Inline code** and **Code block** explicitly, with a language list that is filtered as you type (`rust`, `python`, `sh`, `sql`, `json`, `yaml`, …). The last language used is remembered.
- R3 In the read view, a source block is drawn as a block (monospace, a subtle background, the language name at the top right, a Copy button), with syntax colours for its language. Unknown languages are shown plain.
- R4 In the editor, lines inside a source block use the monospace font and a background, and keep the Org colours of the markers. No syntax colours in the editor (*user, 2026-11-30*).
- R5 Colours follow the theme (light and dark sets).
- R6 `#+begin_example` blocks and `: ` fixed-width lines are shown like code blocks, without colours.

## Design
- `blossom_core::highlight` already tracks "inside a source block" per line (`LineState`). The read view gets `render::Block::Source { lang, text }`.
- Syntax colours: iced's `highlighter` feature (`iced_highlighter`, which uses `syntect` with its bundled syntaxes, a new dependency). Or `two-face` for more languages. Or our own small lexers for a handful of languages, which needs no dependency but is more work and covers fewer languages.
- Toolbar: `format.rs` gets `Format::Block(lang)`, a text splice (S00 R3) around the selected lines.

## Tasks
- [x] Toolbar Code: inline on one line, a block over several lines or on an empty line, and off again on a block (`format::code`, `format::block`); the **Code block…** language box (type to filter, Enter takes it), remembered in `state.toml` (tests `code_is_inline_on_one_line_and_a_block_over_several`, `code_blocks_from_the_toolbar_remember_their_language`) → R1, R2
- [x] Read view: the language and **Copy** at the top right of every code block; example and fixed-width blocks the same, without colours (`code.rs`) → R3, R6
- [x] Syntax colours (`syntect` and `two-face` through iced's `highlighter` feature, approved 2026-11-30; cached per block; Org's language names mapped: `emacs-lisp`/`elisp` → lisp, `shell`/`bash` → sh, …) (tests `known_languages_get_colours_and_others_stay_plain`, `spans_keep_every_byte_in_order`; screenshots light and dark) → R3, R5
- [x] Editor: code and block lines in the code colour and the monospace font → R4

## As built (2026-11-30)
- R2: the menu is a box at the end of the toolbar, not a ▾ on the button: iced has no drop-down button, and a combo box filters as you type. Choosing a language wraps the lines in a block for it; the Code button then uses that language for blocks.
- R4: iced's editor colours and sets fonts per run of text but can't paint a line's background, so a block's lines are told apart by colour and the monospace font.
- R5: the colours are syntect's InspiredGitHub in light themes and Base16 Ocean in dark ones, on the app's own code-block background.
- Dependency: iced's `highlighter` feature added `syntect` 5.3, `two-face` 0.4 and their parsers (`fancy-regex`, `plist`, `bincode`, `yaml-rust`, `linked-hash-map`).

## Decisions
- 2026-11-30 (user): `syntect` approved; syntax colours in the read view only.
