# S20 Import files and emails

Status: **Done** (2026-12-01). Agreed by the user 2026-11-30. Stage 1 (emails) built 2026-11-30; stage 2 (documents, summaries, tags) and stage 3 (OCR, search, limits) built 2026-12-01. Builds on [S07](07-capture-refile-archive.md) (capture), [S08](08-images-diagrams.md) (attachments) and [S09](09-search.md)/[S16](16-search-results-and-models.md) (models, search).

## Goal
Bring an email, PDF or office document into your notes. The original is kept in the vault. The note says what the file is about (a summary and tags) and links to it. Search finds words inside the file even when the note doesn't contain them.

## Requirements
### What a note gets
- R1 **Email** (`.eml`, including Outlook's "Save as .eml") becomes one heading with the subject as its title. `:FROM:`, `:TO:`, `:DATE:` and `:MESSAGE_ID:` go in its properties. The body is converted to Org in full (paragraphs, lists, links, quotes, simple tables). Files attached to the email are saved as attachments and listed as links. Remote images and tracking pixels are dropped.
- R1a *(user, 2026-12-30)* Bold, italic and code from an email are always markup Org reads: `<b>From: </b>Anna` and `<b>From:</b>Anna` both give `*From:* Anna`, never `*From: *Anna`. Bold over a line break is bold on each line. Where Org can't write it (part of a word), the words stay and the bold goes. A plain text email's `*From: *Anna` (Gmail writes those) is put right too.
- R2 **Documents** (`.pdf`, `.docx`, `.odt`, `.doc`, `.rtf`) become one heading with a link to the original, a summary of a few sentences and tags. The full text is not put in the note, even for short documents (*user, 2026-11-30: "what it's about should be enough"*).
- R3 The heading's title comes from the document's own title (PDF metadata or `dc:title`, the first heading, or the first line), else from the file name. The original is named after that title (`invoice-2026-114.pdf`, not `scan0001.pdf`).
- R4 Every imported heading has `:SOURCE:` (a link to the original), `:SHA256:` and `:IMPORTED:` (an inactive timestamp). Importing a file whose hash is already in the vault doesn't make a copy. Blossom says so and offers to open the existing note.
- R5 Tags come from the tags you already use where they fit, plus at most two new ones, three to five in all (*user, 2026-11-30: new tags allowed*).
- R6 Emails get a summary and tags too, above the converted body (*user, 2026-11-30*).

### Finding the text
- R7 The text taken from an imported file is searched by words and by meaning, and a hit opens the note that imported it. That text lives beside the index, like the vectors (S00 R1). It is rebuilt from the original when it is missing.

### Ways in
- R8 Dropping a file on the window or using **Import** (the top bar, beside Capture: S24 R9a, *user, 2026-12-30*; and Ctrl+Shift+I / ⌘I) asks "Attach to this note" or "Import as a note". Import opens the capture editor (S07 R2) on the filled-in entry, so you can edit it before saving. Dropping several files makes one entry each.
- R9 `blsm import FILE… [-t TEMPLATE] [--no-summary]` does the same without the editor, through `blossom_vault::ops` (S07 R4).
- R10 Capture templates get org-capture's link placeholders (`%:from`, `%:to`, `%:subject`, `%:date`, `%:file`) and Blossom's own `%a` (the link to the original), `%(summary)` and `%(body)`. A built-in **Import** template is used when there is none in the config.
- R11 Summarising runs in the background and doesn't stop you from editing the entry. Until it's ready, a line above the entry shows *"Summarising… (12 s)"* (not in the entry's text, so it doesn't get in the way of typing or undo), and you can save without a summary. When it's ready, the summary goes in as one undoable step: a paragraph under the property drawer (above an email's body), with the tags added to the heading.

### Tools
- R12 Text from PDFs comes from a pure-Rust reader. Layout doesn't matter, only the text.
- R13 **Scans** (a PDF page without a text layer, or an image) are OCR'd. The built-in engine, `ocrs`, reads English (Latin alphabet) with no setup. For other languages (Slavic, Chinese, Japanese, …) you install Tesseract and its language packs (`brew install tesseract tesseract-lang`; `pacman -S tesseract tesseract-data-rus tesseract-data-chi_sim tesseract-data-jpn`), and Blossom uses it when it is on PATH, with every language installed for it. When the built-in engine finds no readable text, the note says how to install Tesseract. Settings → Import shows the engine in use and Tesseract's languages (*user, 2026-11-30*).
- R14 `.rtf` needs `pandoc` (`brew install pandoc`, `pacman -S pandoc`). Pandoc can't read the old binary `.doc` (*2026-12-01: pandoc reads only `.docx`*). **Changed 2026-12-06 ([S25](25-review-fixes-v0.4.0.md) R7, user):** Blossom reads Word 97–2003 `.doc` itself; only a `.doc` it can't read (Word 95 and older) uses whichever of `antiword`, `catdoc` or LibreOffice is installed, tried in that order. Each program runs on a copy in a private temporary folder and is stopped after 60 s. Without the program, the file is still imported with its link and title, and the note says what to install **or how to convert the file** (save it as `.docx` in Word or LibreOffice and import that), e.g. *"No summary: install pandoc (brew install pandoc) to read .rtf files. Or open it in TextEdit, Word or LibreOffice, save it as .docx, and import that instead."*
- R15 *(changed 2026-12-30, [S36](36-llama-and-clearer-summaries.md): llama.cpp instead of candle, Gemma 4 added, key points and action items)* Summaries come from a local model run by candle, downloaded once on first use like the search models (S09). Several built-in models are offered, as for search (S16): a small default and bigger and multilingual ones. Server (Ollama, LM Studio) and Off (link and title only) are also choices. Settings shows each model's size, languages and licence. Whoever downloads a model accepts its licence (*user, 2026-11-30*). What matters most is that summaries are **stable and predictable**: the same kind of document gets the same kind of summary, with no drifting and no repeating (*user, 2026-11-30*).

### Safety
- R16 Imported files are untrusted. Parsing runs in the worker with size and time limits: 100 MB per file, 500 pages, 60 s for OCR per page. When a file is too big or broken, it is imported with its link and the note says why. A broken file never crashes the app. The email and DOCX readers have fuzz targets (S11).

## Design
- **Storage:** the original goes in the note's attachments folder (S08: `notes/attachments/inbox/`), so refile and archive treat it like any attachment. It is **copied**, and the file you picked stays where it was (*user, 2026-11-30*).
- **New crate `blossom-import`** (no file I/O, like `blossom-core`): `extract(bytes, kind) → Extracted { title, text, html_body, meta, attachments, pages_without_text }`. Readers:
  - email: `mail-parser` (pure Rust; MIME, character sets, encoded words), with an HTML→Org walker (`html5ever`, or a hand-written walker over `quick-xml` for well-formed HTML);
  - docx/odt: `zip` + `quick-xml`, both already in the build through other crates;
  - pdf: `lopdf` with a small text extractor (or `pdf-extract`);
  - doc/rtf: `pandoc -t plain` when it's on PATH.
- **OCR (R13):**
  - **What is read:** a PDF's pages without text, and imported pictures (`.png`, `.jpg`, `.jpeg`, a new import kind). Pure-Rust PDF rendering is weak, so a scanned page gives its largest embedded image (scanners store one per page). `blossom_import::scan` decodes it to grey pixels. JPEG (`DCTDecode`) goes through the `image` crate's `jpeg` feature, black-and-white CCITT (`CCITTFaxDecode`) through `fax`, and Flate or raw 1- and 8-bit grey or RGB directly. Other encodings (JPEG 2000, JBIG2) are skipped. A picture over 60 megapixels is skipped. *(Dependencies approved by the user, 2026-12-01.)*
  - **Engines:** the built-in one is `ocrs` (pure Rust on `rten`, behind the `builtin-model` feature like the summary models). Its models are `text-detection.onnx` (2.5 MB) and `text-recognition.onnx` (9.7 MB) from the `ocrs` author's model bucket (`ocrs-models.s3-accelerate.amazonaws.com`, which `ocrs-cli` uses), CC BY-SA 4.0 (trained on HierText). They download on first use. The bucket isn't versioned, so they are pinned by size and SHA-256: a changed file fails its check instead of being used. *(The 2024 `.rten` files on Hugging Face read a clean test scan as garbage; these read it right.)* The other engine is `tesseract` on PATH (`blossom_vault::convert`), run on one page at a time written as a PGM file in a private temp folder, with `-l` set to `languages` or every language `tesseract --list-langs` gives (except `osd`), and the 60 s limit.
  - `ocr = "auto"` (default) uses Tesseract when it is on PATH, else the built-in engine. `"builtin"` and `"tesseract"` force one; `"off"` reads no scans.
  - **In the app** it runs on the summary thread, before the summary (R11), since it can take a while. The line above the entry shows *"Reading the scan: page 2 of 5"* (*"Downloading the text-reading model: 3 of 12 MB"* the first time). Pages are read in order; saving or discarding the entry stops it between pages.
  - When it finds text, the scan note leaves the entry and the text joins the document's own text for the summary. It is also written to the search cache (`<index dir>/text/<sha256>.txt`, R7), so search doesn't read the scan again. Saving before OCR ends leaves the note, and search finds the text once the note's file is next indexed.
  - When it finds none, the note stays. With the built-in engine a line is added: *"No readable English text. For other languages install Tesseract (…)."*
  - **`blsm import`** reads scans the same way before the summary, with progress on stderr, unless `--no-ocr` is given.
  - **Settings → Import** gets *Reading scans*: Automatic, Built-in (English), Tesseract and Off. Under the list it says which engine Automatic uses, and Tesseract's languages, or how to install it. `languages` is set in the settings file.
- **Summary** in `blossom-semantic::summary` (it already has candle, tokenizers and the download code). Models are GGUF `Q4_K_M` files, pinned by revision and SHA-256 like S16's, each with its own chat template. Greedy decoding with a repeat penalty, so the same input always gives the same summary. The prompt asks for 2–4 sentences in the document's language and for tags, chosen from the vault's tag list first. The first ~2,000 tokens of text are used.
- **Choosing the models (bake-off).** The first test set (5 short English documents) ruled out SmolLM2-360M, which copied documents and took 35 s to read a prompt. Qwen3 passed but drifts and repeats itself in real use (*user*). Next round, candidates that candle 0.11 runs from GGUF, around 2B parameters (each run capped at 5 GB of memory, since Qwen3-4B once used up the machine's memory):
  - Gemma 3 1B and 4B (Gemma terms): expected to be the most stable.
  - LFM2-2.6B (LFM Open License: free below $10M company revenue).
  - SmolLM3-3B (Apache-2.0; 6 European languages).
  - Phi-4-mini 3.8B (MIT).
  - Qwen3-1.7B (Apache-2.0) as the baseline.
  - Not possible in candle 0.11: Gemma 4 / 3n (no GGUF loader), Granite 4. Zephyr is 7B and dated; DeepSeek has no small summary model.
  - The test set grows to cover long documents (over 2,000 tokens), a Russian and a Chinese document, and a messy email. A summary fails if it misses the key subject, copies the document, repeats a phrase, runs past 600 characters, or loses the `Summary:`/`Tags:` form.
  - The winners become the Settings choices: a default and up to three others.
  - **Round 2 results (2026-11-30, 9 documents, laptop CPU):**
    - SmolLM3-3B passed all 9. It wrote Russian and Chinese summaries in the document's language, with no drift and the same form every time. About 20 s a document, 140 s for the long one.
    - LFM2-2.6B passed 8. It was the most detailed in English and the fastest of the good ones (about 20 s, 72 s for the long one). It answered Russian and Chinese documents in English, with small mistakes in facts.
    - Gemma 3 4B gave good summaries and kept Russian in Russian, but its form slipped (a stray `<`, tags as `<travel>`). It took 25–40 s a document and ran out of memory (7 GB) on the long one. Candle's loader needed a copy (`gemma3.rs`) with smaller rotation tables just to load it.
    - Qwen3-1.7B was the fastest (10 s), but it drifted: Chinese characters in an English summary of a Russian letter.
    - Gemma 3 1B copied the documents and broke down on the long one: out.
    - Phi-4-mini: candle 0.11 can't run it (tied output weights, partial rotation): out.
  - **Chosen (user, 2026-12-01):**
    - `smollm3`, the default until 0.6.3 (now `gemma4`, [S36](36-llama-and-clearer-summaries.md) R5): SmolLM3-3B, 1.9 GB, English, French, Spanish, German, Italian, Portuguese (and it kept Russian and Chinese), Apache-2.0.
    - `lfm2`: LFM2-2.6B, 1.6 GB, the most detailed in English, LFM Open License (free under $10M a year in company revenue).
    - Qwen3 and Gemma aren't built in. Server covers bigger models; its default becomes Ollama's `gemma3:4b`.
    - The bake-off's extra code (Qwen3, Gemma 3 and Phi loaders) is removed.
- **Settings → Import** (a section after Search by meaning; its own `Reset to defaults` clears `[import]`):
  - **Summaries:** one radio list with the built-in models, Server and Off. Each model's line gives what it is good at, its download size and its licence. The licence name links to the licence page.
  - Under the chosen model: *Downloaded*, or **Download now (1933 MB)** with a progress bar and **Cancel**. Downloading runs in the background, so you can close Settings. It is kept to one download at a time, and a finished file isn't fetched again. Otherwise the model downloads by itself the first time an import needs a summary (R11).
  - **Server:** address and model fields with **Apply**, like Search's. Empty fields mean Ollama on this computer with `gemma3:4b`. An API key goes in `api_key_env` in the settings file.
  - **Off:** "Imports get their link and title only."
  - **Reading scans** (R13): see OCR.
- **Background summaries (R11)** run on a thread of the app's own. It keeps the model loaded between imports and lets it go after 5 idle minutes, to give back its ~2 GB of memory.
  - A job carries the entry's title and text, the vault's tags (most used first), and a cancel flag. Saving or discarding the entry sets the flag.
  - The first import that needs a model that isn't downloaded starts the download. The line above the entry then shows *"Downloading the summary model: 120 of 1933 MB"*, and summarising starts when the download ends.
  - Nothing runs when summaries are Off, or when the file gave no text (the note already says why). A failure shows *"No summary: …"* on that line and in the log.
- **Import templates (R10).** With no setting, the built-in Import template is the entry described in R1/R2 (built in code, as now). `[import] template = "i"` names a capture template (by key) to use instead, e.g.:
  ```toml
  [[capture]]
  key = "i"
  name = "Import"
  file = "inbox.org"
  target = "heading"
  heading = "Imported"
  template = "* %:subject\n%(summary)\n\nFrom %:from on %:date; the original: %a\n%(body)"
  ```
  - Placeholders:
    - `%:from` and `%:to`: an email's people.
    - `%:subject`: the email's subject or the document's title.
    - `%:date`: the email's date, else the import time, as an inactive timestamp.
    - `%:file`: the original's file name.
    - `%a`: a link to the stored original, named after it.
    - `%(body)`: an email's converted body and its attachment links. For a document it is empty, or the note on why there is no summary (R2, R14).
    - `%(summary)`: where the summary goes.
    - The usual placeholders (`%U`, `%^{prompt}`, `%?`, …) work too.
  - The property drawer (`SOURCE`, `SHA256`, `IMPORTED`, an email's `FROM`/`TO`/`DATE`/`MESSAGE_ID`) is always added to the template's first heading, so de-duplication (R4) keeps working.
  - The entry goes to the template's file and place. The copies go to that file's attachments folder.
  - `%(summary)` stays in the entry as written until the summary replaces it. Saving before then removes it, along with a line left empty. A template without `%(summary)` gets the summary under the drawer, like the built-in one. Tags always go on the first heading.
  - A `template` that names no capture template is a settings problem, reported like other settings problems. Imports then use the built-in template.
  - `blsm import -t KEY` uses that template. `blsm import` also writes summaries, the same way, unless `--no-summary` is given. Its first run downloads the model and shows progress on stderr, like `search --semantic`.
- **Tags without a model:** for R5 the vault's tags are also ranked by meaning against the text with the search model already in use. That keeps tags consistent even when the summary model is off.
- **Search (R7):**
  - An imported heading (one with `:SHA256:`) gets an `attachment_text` field in its index record. It holds the text of its `SOURCE` and of every file its body links to, when that file is a PDF or document inside the vault. That covers an email's attachments. An `.eml` source adds nothing, as its body is the note.
  - Each file's text is cached as `<index dir>/text/<sha256 of the file>.txt`. Recreating the index keeps that folder, like the vectors. A missing cache file is rebuilt from the original when the note's file is indexed.
  - Plain-text search matches it, with the title and body: a hit is the importing heading. At most 256 KB of text per heading is kept; a longer document is searched in its first 256 KB.
  - Search by meaning embeds the note's text followed by the start of the attachment text, so a note with a short summary is still found by what the document says. *(Changed 2026-12-30, S35 R1: all of both, in parts.)*
  - Files over 100 MB are skipped, like at import.
- **Limits (R16):**
  - 100 MB per file, at import and when indexing (R7) or reading a scan.
  - 500 pages per PDF, for its text and for OCR.
  - 60 s to read a document's text (`blossom_vault::import`). The reading runs on a thread of its own; past the limit it is left to finish in the background and the import goes on with the note *"No summary: the file took too long to read."* (`Problem::TooSlow`). The outside programs (pandoc, antiword, catdoc, LibreOffice) are stopped at 60 s, as before.
  - OCR: Tesseract is stopped after 60 s per page. The built-in engine can't be stopped mid-page, so a page is first scaled down to at most 3,500 pixels on its longer side (an A4 page at 300 dpi), which keeps it to seconds. A picture over 60 megapixels isn't read at all.
- **Fuzzing (R16):** the target `files` feeds any bytes to the DOCX, ODT and PDF readers and to the scan decoders (`Scan::open`/`page`, `picture`). The first byte picks the reader. Seeds (a small DOCX, ODT, PDF, scanned PDF and PNG) are in `fuzz/seeds/files`. No panic, and every picture has `width × height` pixels.
- **README:** a section *Importing files and emails*: what an import gives, the models and their downloads, Tesseract for other languages, and the `[import]` settings.
- Config `[import]`: `summary = "smollm3" | "lfm2" | "server" | "off"`, `template = KEY`, `ocr = "auto" | "builtin" | "tesseract" | "off"`, `languages = ["eng", "rus"]`. Defaults need none of it.

### Example
```org
* Invoice 2026-114 (ACME GmbH)                                :finance:invoice:
  :PROPERTIES:
  :SOURCE:   [[file:attachments/inbox/invoice-2026-114.pdf]]
  :SHA256:   9f2c…
  :IMPORTED: [2026-11-30 Mon 10:15]
  :END:
  Invoice from ACME GmbH for October hosting and support, €1,240.00,
  payable by bank transfer within 14 days.
```

## Tasks
- [x] Agree the open questions; the user approves new dependencies (`mail-parser`, `lopdf`, `ocrs`/`rten`, maybe `html5ever`). *(`html5ever` wasn't needed: a forgiving tag scanner does.)*
- [x] `blossom-import` crate: email reader (`mail-parser` 1.0 with `full_encoding`) + HTML→Org (`html.rs`); tests on an Outlook-shaped fixture. *No real Outlook exports were available; if one imports badly, it will be fixed separately.* → R1, R16
- [x] Markers Org reads (`blossom_import::emphasis`: a line's styles are worked out first, then written; tests `labels_are_bold_without_their_space`, `emphasis_org_can_read`, `gmail_labels_in_plain_text`; the fuzz target `import` checks that no text is lost) → R1a
- [x] DOCX/ODT/PDF text and title (`blossom_import::document`); `.rtf` through pandoc, `.doc` through antiword, catdoc or LibreOffice (`blossom_vault::convert`, 60 s limit, private temp folder); a note says what to install; tests `a_docx`, `an_odt`, `a_pdf`, `a_document_is_named_after_its_own_title` → R2, R3, R12, R14
- [x] Import operation (`blossom_vault::import`: `prepare_import`, `find_import`, `discard_import`): copy named after the title, SHA-256, de-dupe, entry, an email's attachments beside it; `blsm import FILE… [-f FILE]` (`-t` and `--no-summary` came with R10) → R4, R9
- [x] Capture template placeholders (`capture::Context::fields`) and the Import template: `[import] template = KEY`, else the built-in entry; the drawer always added (`Prepared::with_template`); `%(summary)` filled or removed; `blsm import -t KEY`, summaries in `blsm` and `--no-summary`; tests `expands_fields`, `an_import_template_gets_the_placeholders_and_the_drawer`, `an_import_uses_the_import_template`, `import_with_a_template_and_a_summary` → R9, R10
- [x] App: the drop banner (Attach to this note / Import as a note / Cancel; with no note open a drop imports), **Import…** in the sidebar and Ctrl+Shift+I / ⌘I, one capture per file in turn, Discard removes the copies, an already-imported file opens its note (test `a_dropped_file_is_imported_through_capture`) → R8
- [x] Background summary in the capture editor: the app's summary thread (`summaries.rs`, model kept for 5 idle minutes), a status line above the entry, the first import downloads the model, the summary goes in as one undoable step (`blossom_import::with_summary`), saving or discarding stops it; tests `a_summary_goes_under_the_drawer`, `an_import_gets_its_summary_in_the_background`, `an_import_waits_for_the_summary_model`, and `a_real_summary_through_the_thread` (with `BLOSSOM_SUMMARY_DATA`) → R11
- [x] Summary model: download, load, prompt, tags; Server and Off (`blossom_semantic::summary`, `summarise`); Settings → Import with each model's licence, download with progress and Cancel, server fields, Reset; `[import]` in the settings file's template; test `the_settings_panel_writes_import_choices`, screenshot `settings-import` → R5, R6, R15
- [x] Attachment text in the index (words and meaning): `NoteRecord::attachment_text` filled at indexing (`blossom-index` `attachments.rs`, `blossom_vault::file_text`), cached in `<index dir>/text/`, kept on rebuild; matched by plain-text search, its line shown as the result's snippet; the start of it in the meaning passage; index schema 4; tests `imported_files_are_searched_by_their_text`, `an_imported_file_is_found_by_its_meaning` → R7
- [x] OCR: page images from scanned PDFs and imported pictures (`blossom_import::scan`: JPEG, CCITT, raw/Flate), the built-in engine (`blossom_semantic::ocr`, `ocrs` with pinned models) and Tesseract (`blossom_vault::convert::Tesseract`); read on the summary thread before the summary, with progress, the scan's note removed once read, the text cached for search; `blsm import` reads scans too (`--no-ocr`); Settings → Import *Reading scans*; tests `raw_grey_and_rgb_pages`, `a_jpeg_page_and_a_picture`, `a_ccitt_page`, `tesseract_is_given_the_page_and_languages`, `a_scanned_import_is_read_before_its_summary`, `import_reads_a_scan_with_tesseract`, and with real models `real_scans_with_the_builtin_engine` and `a_real_scan_through_the_thread` (`BLOSSOM_OCR_DATA`, `BLOSSOM_OCR_SAMPLES`) → R13
- [x] Limit 100 MB per file (app and `blsm`); fuzz target `import` (email reader, HTML→Org, plain text: no panics, never a heading; 855,790 runs, none failed) → R16
- [x] Time limits: 60 s to read a document's text (`within`, `Problem::TooSlow`), Tesseract 60 s per page, built-in OCR pages shrunk to 3,500 px (`Picture::at_most`); fuzz target `files` (DOCX, ODT, PDF text, scan pages, pictures; seeds in `fuzz/seeds/files`; 2,304,185 runs, none failed); README *Importing files and emails*; tests `slow_reading_is_given_up`, `large_pictures_are_shrunk` → R16

## As built (stage 1, 2026-11-30)
- The import goes to the inbox (config `inbox`), at the bottom, or to the Import template's file and place (R10). The capture editor doesn't offer other files or templates, as the copies sit in that file's attachments folder and its links are relative to it.
- The key is Ctrl+Shift+I on Linux (plain Ctrl keys belong to the editor, as for the other app keys) and ⌘I on macOS.
- Email bodies: the HTML part when there is one, else the text part. Pictures referenced from the body (`cid:` logos, signatures) aren't kept as attachments; a forwarded email is kept as `<subject>.eml`.
- Documents and other files are copied and get a heading with their file name and the source properties; their summaries and tags are stage 2.
- Search (R7): a file's text is read again from the original when its note's file is first indexed, rather than handed over by the import; that is quick for PDFs and documents. A scan's text is written to the cache by OCR (R13) instead, and indexing never caches an empty text, so a later read fills it.
- OCR (R13): the built-in engine reads a clean 300-dpi-like page in under a second in a release build. Pictures and pages are greyscaled first. A PDF mixing text pages and scanned pages has its scanned pages read too, and that text follows the document's own. Imported `.png`/`.jpg` files are a new import kind (`Kind::Picture`) whose note says it is a picture until read.

## Decisions
- 2026-12-01 (user): summary models SmolLM3-3B (default) and LFM2-2.6B, after the bake-off.
- 2026-11-30 (user): copy, don't move; new tags allowed; emails get a summary too; several summary models offered like search's, stability first, the downloader accepts each model's licence (replaces "small and English-only default"); OCR is `ocrs` for English, and Tesseract (installed by the user, found on PATH) for every other language; `.doc` through optional pandoc.
