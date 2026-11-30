# S23 Code blocks with syntax colours

Status: **Agreed** (inbox `~/Notes/blossom.org`, 2026-11-30). Changes [S14](14-editor-toolbar-and-metadata.md) (toolbar).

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
- [ ] Toolbar Code: inline vs block, language menu → R1, R2
- [ ] Read view source block with Copy → R3, R6
- [ ] Syntax colours (`syntect` through iced's `highlighter` feature, approved 2026-11-30) → R3, R5
- [ ] Editor block styling → R4

## Decisions
- 2026-11-30 (user): `syntect` approved; syntax colours in the read view only.
