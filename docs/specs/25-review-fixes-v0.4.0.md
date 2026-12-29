# S25 Fixes from the review of v0.4.0 to main

Status: **Done** (2026-12-06; code review of `v0.4.0..main`, 2026-12-06; the user asked for every finding to be fixed). Changes [S20](20-import-files-and-emails.md).

## Goal
Fix what the review found in importing (S20): crashes, lost typing, imports that stall, wrong search text and slow indexing. Read `.doc` files without outside programs, and when a file still can't be read, tell the user how to get one that can (*user, 2026-12-06*).

## Requirements
### Crashes and lost work
- R1 An HTML email whose link holds a line break (`<a>Anna<br>Привет</a>`) imports without a panic, and the link's label is the text after the break. Turning HTML into Org never cuts a string inside a character.
- R2 An import never replaces an open capture. The worker prepares one file at a time. When one is ready while a capture is open, the new one waits and opens when that capture closes. A file that fails to import, or that is already imported, moves the queue on.
- R3 Closing any capture, saved or discarded, starts the next waiting import, so an import picked while a normal capture was open doesn't wait for ever.

### What a note gets
- R4 A summary never starts a heading. A summary line starting with `*` and a space (a model's bullets) gets a space in front, as an email's body does, also inside a list of the email.
- R9 A title (an email's subject, a document's title) is plain text in its heading. A first word that is one of the vault's TODO keywords or `COMMENT`, a priority cookie (`[#A]`) and trailing tags (`:urgent:`) are put in `=…=`. The original is still named after the title as it was (`todo-list-for-the-move.eml`).
- R10 An Import template that has its own property drawer gets the import's properties (`SOURCE`, `SHA256`, `IMPORTED`, an email's `FROM` …) in that drawer, not in a second one.

### Search
- R5 What OCR reads in a file is kept in a cache file of its own (`<index dir>/text/<sha256>.ocr.txt`) and added after the file's own text. A PDF with text pages and scanned pages is found by the words on both. A cache from before S25 is sorted out once: an old `<sha>.txt` that differs from the file's own text was OCR's and is moved to the OCR file.
- R6 Indexing doesn't read and hash an imported file again once its text is cached. The cache is keyed by the heading's `:SHA256:`, and for other links by the file's path, size and time. A file with no text (a scan, a broken file, an email) is cached as having none, so it isn't read again on every sync. When it had none only because a program was missing (pandoc, antiword …), it is read again once that program is installed.

### Reading documents
- R7 `.doc` (Word 97–2003) is read by Blossom itself, with no outside program. It reads the compound file with the `cfb` crate (MIT, approved by the user 2026-12-06). Its main text comes out as paragraphs. A field shows its result, not its code. Table rows become lines with ` | ` between cells. A password-locked `.doc` says so. Word 95 and older files go to antiword, catdoc or LibreOffice as before (S20 R14). LibreOffice runs with a profile of its own in the private temporary folder, so it works while the user has LibreOffice open. When the file still can't be read, the note gives the options *(user, 2026-12-06)*, worded for the user's system:
  - no program installed: *"No summary: Blossom couldn't read this .doc file; it may be from Word 95 or older. Open it in LibreOffice or Word, save it as .docx, and import that instead. Or install antiword from your package manager and search finds its words too."* (macOS: `brew install antiword`, and Pages as an app to convert in; Windows: install LibreOffice);
  - the programs failed: *"No summary: Blossom couldn't read this .doc file. If it opens in Word or LibreOffice, save it as .docx there and import that instead."*;
  - `.rtf` without pandoc: *"No summary: install pandoc … to read .rtf files. Or open it in … Word or LibreOffice, save it as .docx, and import that instead."*;
  - a locked file: *"No summary: the file is locked with a password. Open it, save a copy without the password, and import that instead."*
- R11 A scanned PDF page in CCITT fax encoding always gives a picture of exactly `width × height` pixels, even when its lines are narrower than the picture (*found by fuzzing, 2026-12-06*).
- R8 A summary prompt always fits the model's context (4,096 tokens with the answer's 320). The document is cut by counting tokens, not only characters, so a long Chinese or Russian document still gets a summary.

## Design
- R1: `html::Writer` puts every open link's start back to 0 when it ends a line or a table cell (`links_restart`), and `close_link` steps back to a character boundary.
- R2–R3: `Imports` gets `preparing` (the file the worker is reading) and `ready` (prepared imports waiting their turn). `next_import` opens a ready one when capture is free, else sends the next `PrepareImport` when none is being prepared. A failed import comes back as `Event::ImportFailed`, not the general `Event::Error`, so it is known to be the import's. If the worker stops while preparing, that file is reported and not tried again.
- R4, R9: `blossom_import::never_a_heading` and `plain_title`. The vault passes its keywords (`prepare_import`).
- R5–R6: `blossom-index` `attachments.rs`: `<key>.txt`, `<key>.none` (the programs that would read it, one per line) and `<sha>.ocr.txt` (`ocr_text_path`, used by the app and `blsm`). `blossom_vault::file_text` returns `FileText { text, readers }`. A `layout-2` marker in the cache folder records the new layout. On first open, old `.txt` files are renamed `.old` and sorted out when next used. The index schema goes to 5, so every file is indexed again (the cache is kept).
- R7: `blossom_import::doc`, from Microsoft's [MS-DOC]: the FIB (`wIdent` 0xA5EC, `nFib` ≥ 0x00C1, `fEncrypted`, `fWhichTblStm`, `ccpText`, `fcClx`/`lcbClx`), then the `Clx` piece table. Each piece is 8-bit Windows-1252 (`fCompressed`) or UTF-16. Only characters `0..ccpText` are read, at most 2 MB of text. `document::extract("doc", …)` uses it. `blossom_vault::import::read_document` runs it within the 60 s limit and falls back to `convert::outside` only when it returns `Broken`. New `Problem::DocUnreadable`. Fuzz target `files` gets a fifth reader (`.doc`) and a seed.
- R8: `Summariser::prompt_tokens` encodes the chat and, while it is longer than `CONTEXT − MAX_NEW`, reads fewer characters in proportion (`prompt_reading`).

## Tasks
- [x] HTML link across a line break (test `a_link_across_a_line_break`) → R1
- [x] Import queue: waits for an open capture, one prepared at a time, moves on after any capture and after a failure (test `imports_wait_for_an_open_capture`; summary tests close their capture before the next import) → R2, R3
- [x] Summary never a heading; plain titles; a template's own drawer (tests `a_summary_never_starts_a_heading`, `a_title_is_plain_text`, `a_subject_is_not_a_task`, `an_import_template_gets_the_placeholders_and_the_drawer`) → R4, R9, R10
- [x] Search cache: OCR text apart, keyed by `:SHA256:`, files with no text remembered, old caches sorted out, schema 5 (tests `ocr_text_joins_the_files_own_and_nothing_is_read_twice`, `an_old_cache_is_sorted_out`) → R5, R6
- [x] Built-in `.doc` reader (`cfb`), notes with options, LibreOffice profile (tests `a_word_97_document`, `only_the_main_text`, `nested_fields_keep_what_they_show`, `libreoffice_gets_a_profile_url`; `real_word_files` with `BLOSSOM_DOC_SAMPLES`: Apache POI's sample `.doc` files read, the locked one says so, Word 6 and 95 fall back), README → R7
- [x] Prompt cut by tokens (test `a_long_prompt_is_cut_to_fit`) → R8
- [x] CCITT picture size (`scan::ccitt` sized by `width × height`, not the buffer's capacity; test `a_ccitt_page_is_its_size` with the fuzzer's input) → R11
- [x] Fuzz target `files` with `.doc` and a seed: the first 10-minute run found R11; after the fix, 2,453,610 runs in 10 minutes, none failed; `make check` passes → R1, R7, R11

## Decisions
- 2026-12-06 (user): fix every finding of the review; read `.doc` without outside programs, adding `cfb`; when a file can't be read, the note offers both ways forward: install a program, or convert the file (to `.docx`) and import that.
- 2026-12-06: a `.doc` once imported with "no summary" isn't imported again (the same bytes find the first note, S20 R4), so the note doesn't say "import it again" after installing a program. It says search will then find the file's words, which R6 does.
- 2026-12-29 (user): R4 also covers a line inside an HTML list (`<li>Price<br>* without tax</li>`), where the space was taken away again. Found by the `import` fuzz target; fixed in 0.6.1 (test `a_line_in_a_list_never_starts_a_heading`).
