# Blossom

Org mode note taking for the desktop, modelled on the Android app Bloom.

Blossom works on a folder of `.org` files (a "vault") and edits them in place,
so Emacs, git and Syncthing keep working on the same files. It comes as two
programs:

- `blossom`, the desktop app: outline, reading view, section editor, agenda,
  capture, moving notes between files, archive, inline images and diagrams.
- `blsm`, the command-line tool: search, agenda, capture and todo lists.

## Install

Download a file for your system from the
[releases page](https://github.com/kvantos/blossom/releases).

| System | File | How to install |
| --- | --- | --- |
| Debian 12+, Ubuntu 22.04+ | `blossom_VERSION_amd64.deb` | `sudo apt install ./blossom_VERSION_amd64.deb` |
| Arch Linux | `blossom-VERSION-1-x86_64.pkg.tar.zst` | `sudo pacman -U ./blossom-VERSION-1-x86_64.pkg.tar.zst` |
| Any Linux, no install | `Blossom-VERSION-x86_64.AppImage` | `chmod +x Blossom-*.AppImage` and run it (the app only, without `blsm`) |
| Any Linux | `blossom-VERSION-linux-x86_64.tar.gz` | `sudo tar -xzf blossom-VERSION-linux-x86_64.tar.gz -C /usr/local --strip-components=1` |
| macOS, Apple Silicon | `Blossom-VERSION-macos-arm64.dmg` | Open it and drag Blossom to Applications |
| macOS, Intel | `Blossom-VERSION-macos-x86_64.dmg` | Open it and drag Blossom to Applications |

`SHA256SUMS` on the release page lets you check a download:
`sha256sum -c SHA256SUMS --ignore-missing`.

On macOS the app isn't signed yet, so macOS blocks it the first time:

- macOS 15 (Sequoia) and newer: open Blossom once and close the warning, then go
  to System Settings → Privacy & Security, scroll down to the message about
  Blossom and click Open Anyway.
- macOS 14 and older: right-click Blossom in Applications, choose Open, then
  Open again.

After that it opens normally. The `.dmg` also holds `blsm`; copy
it to a folder on your `PATH`, for example `sudo cp /Volumes/Blossom*/blsm /usr/local/bin/`.

## Build from source

You need Rust 1.99 or newer (from your distribution or [rustup](https://rustup.rs)),
a C compiler and `make`.

```sh
git clone https://github.com/kvantos/blossom.git
cd blossom
make            # builds both programs, fetches llama.cpp (62 MB) for summaries
make install    # installs them for you, under ~/.local
```

`make install` puts `blossom` and `blsm` in `~/.local/bin`, plus a desktop entry
and icons so Blossom appears in your app launcher. No `sudo` is needed. If
`~/.local/bin` isn't on your `PATH`, it tells you; add it to use `blsm` by name.
`make install` doesn't build anything, so run `make` first.

- For everyone on the machine: `sudo make install` installs under `/usr/local`.
- Somewhere else: `make install PREFIX=/opt/blossom`.
- To remove it: `make uninstall` (or `sudo make uninstall`, the same way you installed).
- To build packages yourself: `make dist` (tarball), `make deb`, `make appimage`
  (needs `appimagetool`), or `make dmg` on macOS. `make help` lists everything.
- To run the checks CI runs: `make check`.
- To look at every screen: `make screens` saves screenshots of each screen in
  each theme to `target/screens/`, on a demo folder (your own notes and
  settings aren't touched). `make walkthroughs` plays the scripted tasks in
  `docs/walkthroughs/` the same way and says how many clicks and key presses
  each took.
- To fuzz the parser and the editing code (stable Rust plus a C++
  compiler): `make fuzz-all SECS=60`,
  then `make fuzz-valgrind` to check every interesting input for memory
  errors (needs `valgrind`).

Without `make`, `cargo install --locked --path crates/blossom-app` and
`cargo install --locked --path crates/blsm` install the two programs into
`~/.cargo/bin` (without the desktop entry and icons).

## Getting started

Point Blossom at your folder of org files:

```sh
blossom ~/notes
```

or just run `blossom` and choose the folder. Blossom remembers it in
`~/.config/blossom/config.toml`, so `blossom` opens it next time and `blsm`
uses it too:

```sh
blsm search i.todo t.work   # open tasks tagged work
blsm agenda                 # the next 7 days
blsm capture Buy milk       # a new heading in inbox.org
```

### Search by meaning

Type in the search field at the top, then choose **Meaning** at the top of
the results. It finds headings about the same thing even when they use other
words; headings that contain your words come first, and notes that aren't
close are left out. The results take the place of the headings list: click
one (or use ↑ ↓) to read it on the right, and click a file in the sidebar or
press Esc to go back. The first time, Blossom offers to download a small
English model (134 MB), then reads your notes once in the background. From
the command line, `blsm search --semantic` does the same:

```sh
blsm search --semantic something to cook tonight
blsm search --semantic t.work how did the budget meeting go   # filters still narrow
```

`blsm` downloads the model without asking. After the first time only new
and changed headings are read, and a search takes a fraction of a second.
Everything runs on your computer.

You can type a question as you would ask it ("what is left for the crosswalk
task"): notes with the words that matter come first, and Blossom says when no
note has them. Notes and imported emails are read to the end, with their
parent headings and, for an email, who sent it and when; the result shows the
line that fits. If something seems to be missing from the results, **Settings →
Search by meaning → Read all notes again** starts over.

**Answer**, above the results, has a language model on your computer write a
short answer from the closest notes, with the words it rests on and a link
to the note. When the notes don't say, it says so. It is a small model and
can be wrong, so check the quote. "What is left for the crosswalk task"
needs no model: Blossom lists the open tasks and unchecked boxes under that
heading. The model is the one that writes summaries, chosen in **Settings →
Import**.

#### Choosing a model

**Settings → Search by meaning** lists the models, or set `model` under
`[semantic]` in `config.toml`:

| `model =` | Languages | Download | Notes |
| --- | --- | --- | --- |
| `"english"` | English | 134 MB | the default |
| `"english-base"` | English | 439 MB | better results, slower |
| `"english-mini"` | English | 91 MB | fastest, a little less exact |
| `"multilingual"` | about 100 | 488 MB | |
| `"multilingual-base"` | about 100 | 1.1 GB | better results, slower |
| `"custom"` | | | a model folder of your own, see below |
| `"server"` | | | Ollama or another OpenAI-compatible server |

#### Installing a model by hand

If Blossom can't download for you (no internet on that computer, a proxy),
download the model's three files yourself and let Blossom check and copy
them: **Settings → Search by meaning → Install from folder…**. Or copy them
into the model's folder yourself; **Show folder** opens it. The folder is
`~/.local/share/blossom/models/<id>/` on both Linux and macOS (older
versions used `~/Library/Application Support/blossom` on macOS; Blossom
moves it on first start), where `<id>`
is, for example, `bge-small-en-v1.5-5c38ec7` (Settings shows the exact
one). For the default English model:

```sh
dir=~/.local/share/blossom/models/bge-small-en-v1.5-5c38ec7
mkdir -p "$dir" && cd "$dir"
base=https://huggingface.co/BAAI/bge-small-en-v1.5/resolve/5c38ec7c405ec4b44b94cc5a9bb96e735b38267a
for f in config.json tokenizer.json model.safetensors; do curl -LO "$base/$f"; done
```

The files must come from the exact revision Blossom expects (Settings and
the table in `crates/blossom-semantic/src/model.rs` give it); files from
another revision are refused rather than mixed up.

#### A model of your own

Any sentence-embedding model built on **BERT** or **XLM-RoBERTa**, in
safetensors format, works. To tell from its Hugging Face page:

- *Files and versions* has `config.json`, `tokenizer.json` and
  `model.safetensors` (a `pytorch_model.bin` alone isn't enough).
- `config.json` says `"model_type": "bert"` or `"model_type": "xlm-roberta"`.
  For example `BAAI/bge-small-en-v1.5` (bert) works;
  `sentence-transformers/all-mpnet-base-v2` (mpnet) doesn't.
- If there is a `1_Pooling/config.json`, keep it in the folder: it says how
  the model makes one vector from a text (Blossom uses the average
  otherwise).
- The model card says whether searches and notes need a prefix. e5 models
  want `query: ` and `passage: `; bge models want
  `Represent this sentence for searching relevant passages: ` before
  searches only; many need none.

Download those files into a folder, then:

```toml
[semantic]
model = "custom"
custom_path = "~/models/e5-large"
query_prefix = "query: "
passage_prefix = "passage: "
```

Blossom reads the notes again whenever the model's files change.

#### Other models: a server

For anything else (other architectures, large models, a GPU), run the model
in [Ollama](https://ollama.com) (or LM Studio, llama.cpp's server, or any
OpenAI-compatible embeddings API) and point Blossom at it:

```toml
[semantic]
model = "server"
server = "http://localhost:11434/v1"
server_model = "nomic-embed-text"
# api_key_env = "OPENAI_API_KEY"   # the variable that holds the key, if one is needed
```

### Files

The sidebar lists your `.org` files, by name (folders first) or with the
most recently changed first; the choice under the folder name is remembered
for each notes folder. The headings of a file can be sorted too, also by when
you last edited them (Blossom remembers that on this computer). When the list is longer than the window, **Show
more** opens the rest.

Right-click a file to rename it, move it to a folder, show it in your file
manager, or delete it (it goes to the trash, and Undo brings it back).
Right-click a heading in the outline to edit, move, mark done, export,
archive or delete it, or to add a subheading; Shift+F10 or the Menu key opens the same menu from the keyboard.

### Capturing and moving notes

**Capture** in the top bar (Ctrl+Shift+N, ⌘N) starts a new entry in the
file you have open, at its end; with no file open it goes to `inbox.org`.
The file picker at the top of the entry changes where it goes. Templates in
`config.toml` that name their own file (such as the journal) keep it.

To move a heading, with everything under it, to another file, drag it from
the outline onto the file in the sidebar, or use **Move to…** above the note
to put it in another file or under another heading. Both can be undone.
Within the outline, drop it between two headings to change the order, or on
the middle of one to put it inside.

### Importing files and emails

Drop an email (`.eml`), a PDF, a Word or OpenDocument file, or a picture on
the window and choose **Import as a note**, or use **Import** in the top
bar, next to Capture (Ctrl+Shift+I, ⌘I). Blossom copies the file into the
attachments folder next to your inbox
and opens a new entry for it in Capture: the email's subject or the
document's title, a link to the copy, and for an email its sender, date,
body and attachments. A short summary and tags are written on your computer
while you look at it; save when you like, and the summary goes in when it's
ready. Importing the same file twice opens the first note instead.

- **Summaries** come from a small model downloaded the first time it's
  needed: Gemma 4 E2B (3.1 GB, the default, over 100 languages, Apache-2.0),
  SmolLM3 3B (1.9 GB, Apache-2.0; still used if you already have it and chose
  nothing else) or LFM2 2.6B (1.6 GB, LFM Open License). **Settings →
  Import** shows each one's licence, can download it ahead of time, or uses a server such as Ollama instead, or
  turns summaries off. To install one by hand, see
  [below](#installing-a-summary-model-by-hand).
- **Scans and pictures** are read before they are summarised. The built-in
  reader handles English (12 MB, downloaded the first time). For other
  languages install [Tesseract](https://tesseract-ocr.github.io/) with
  its language packs (`brew install tesseract tesseract-lang`,
  `pacman -S tesseract tesseract-data-rus`, `apt install tesseract-ocr
  tesseract-ocr-rus`); Blossom uses it when it's installed.
- **Search** finds an imported file by the words inside it, not just by its
  note.
- **Old formats**: Word `.doc` files from Word 97 to 2003 are read with
  nothing to install. Older ones (Word 95 and before) need antiword, catdoc
  or LibreOffice, and `.rtf` needs pandoc. Without them the file is still
  imported, and its note says what to install, or to save the file as
  `.docx` in Word or LibreOffice and import that instead.
- Files over 100 MB aren't imported, only the first 500 pages are read, and
  a file that takes over a minute to read is imported with its link only.

From the command line, `blsm import FILE…` does the same (`--no-summary`,
`--no-ocr`, `-t KEY`). To shape the entry yourself, point `template` under
`[import]` at one of your capture templates, which can use `%:subject`,
`%:from`, `%:to`, `%:date`, `%:file`, `%a` (the link), `%(body)` and
`%(summary)`:

```toml
[import]
template = "i"          # the capture template imports use
# summary = "gemma4"    # or "smollm3", "lfm2", "server", "off"
# graphics = "auto"     # or "on", "off": a graphics card for that model
# ocr = "auto"          # or "builtin", "tesseract", "off"
# languages = ["eng", "rus"]   # Tesseract's languages; default: all installed
```

An imported note starts with the summary: what it is all about, the key
points as a list, and the action items as checkboxes if there are any. A
line (`-----`) stands between that and the original text.

#### Installing a summary model by hand

A model is one file. Download it, then choose its folder with **Settings →
Import → Install from folder…**, where the file is also a download link:

- SmolLM3: [SmolLM3-3B-Q4_K_M.gguf](https://huggingface.co/unsloth/SmolLM3-3B-GGUF/resolve/a7bc17204c8a326d6bd6e466e076959eddae2025/SmolLM3-3B-Q4_K_M.gguf)
- Gemma 4 E2B: [gemma-4-E2B-it-Q4_K_M.gguf](https://huggingface.co/unsloth/gemma-4-E2B-it-GGUF/resolve/0314792d7f1f7e229411f620751375812bb9faf2/gemma-4-E2B-it-Q4_K_M.gguf)
- LFM2: [LFM2-2.6B-Q4_K_M.gguf](https://huggingface.co/LiquidAI/LFM2-2.6B-GGUF/resolve/a759abdc5955d4ca97763e5cb7ff3940589ba898/LFM2-2.6B-Q4_K_M.gguf)

#### What runs the model

[llama.cpp](https://github.com/ggml-org/llama.cpp) comes with Blossom's
packages and runs the summary and answer models. **Settings → Import →
Graphics card** says whether it uses one: *Automatic* does when the computer
has a separate card (through Vulkan on Linux) or Apple Silicon, and leaves
out graphics built into a processor, which are usually slower than the
processor itself. On Apple Silicon it needs macOS 13.3 or newer. If you
build Blossom for another kind of processor, it uses `llama-server` from
your `PATH`; a server such as Ollama works everywhere.

### Editing a note

Above a note, **Edit** (Ctrl+Shift+E, ⌘E) opens it for writing; hover any
button for what it does. Status, priority, tags and dates are set from the
fields above the text, in the editor and in Capture alike: type a tag and
press Enter or space to add it (Blossom suggests tags you already use; ↓
and Enter pick one), click a tag's × to remove it, and pick dates from the
calendar button (arrows move, Enter picks, **No date** clears). The level
picker in the formatting toolbar turns the line into Heading 1, 2, … or
plain text. Tab and Shift+Tab, or **Indent** and **Outdent**, move lines and
lists in and out.

**A−** and **A+** change the text size for the open file only. If Chinese
characters look small beside the letters, make them larger under
**Settings → Appearance**.

In the reading view, drag over text to select it, then right-click to copy
it, plain or with its formatting for an email or a word processor.

### Pictures

**Picture…** copies pictures into your notes folder and shows them in the
note; dropping or pasting one works too. Right-click a picture, or a link to
an attached file, to open it, show it in its folder, or copy its path or the
picture itself. **Read text** finds the text in a picture, on your computer,
with the reader chosen under **Settings → Import**: copy it, insert it below
the picture, or use a date in it as the heading's Scheduled or Deadline.

### Exporting

**Export…** above a note, or in a heading's right-click menu, saves the
heading and everything under it as a PDF, or as a Markdown file with its
pictures in a folder beside it. The note itself isn't changed.

### Checking spelling, grammar and style

**Check** in the editor marks what could be better, in the whole text or in
the part you selected: spelling in red, grammar in violet, style in blue.
The list gives the reason for each and puts a suggestion in with a click;
Undo takes it back. **Check grammar** reads every sentence with a language
model and can take minutes.

The checking is done by [OfflineGloss](https://github.com/kvantos/offlinegloss),
a separate program that works offline. Blossom uses `offlinegloss` when it is
on your `PATH`; **Settings → Writing** takes another place, or the address and
token of an OfflineGloss server, and shows what is ready. You install its
dictionaries and models yourself, for example
`offlinegloss dict install wikt-en-en` for English spelling. What isn't there
is skipped, and Blossom says so.

```toml
[writing]
# program = "~/bin/offlinegloss"
# server = "http://192.168.1.5:7737"   # used instead of the program
# token = "..."
```

### Diagrams

**Diagram…** above a note draws a diagram and links it there; **Edit diagram**
under a diagram opens it again. Diagrams are saved as an Excalidraw file
plus an SVG beside it, so Emacs, GitHub and Excalidraw can show or edit them.
Click with the Text tool to type right on the canvas; double-click a text or
a shape to edit its text or label; Esc or a click elsewhere finishes. Text
written as `|md **bold**, *italic*, `code`|` is drawn as Markdown (also
`# heading` lines and `- ` bullets); other text is shown as typed. The wheel
or Space+drag (or the middle button, or Ctrl+drag) moves around, Ctrl+wheel
zooms, and the % button zooms to fit the drawing or back to 100 %.

### Agenda

**Agenda** in the top bar shows a week (an hour grid), a month, a quarter or
a year. Above the calendar, **Ongoing** lists headings with both SCHEDULED
and DEADLINE, or a date range like `<2026-11-09 Mon>--<2026-12-20 Sun>`, as
bars filled to their progress (`[3/8]`, checkboxes or child TODOs). Hover an
item for its details; click it to open it. From the keyboard, Tab (or ↓ ↑)
moves through the items, Enter shows an item's card and Enter again opens it,
Esc hides the card. The files menu at the end of
the toolbar shows all files or only the ones you tick. Drag the line between
Ongoing and the calendar to give either more room. Week start, working hours and up
to two extra time zones are under **Settings → Agenda**.

### Messages

Messages appear on one line at the bottom of the window and fade after a few
seconds; nothing pops up. After moving, archiving or capturing, the line
offers **Undo** until the next message; after an export, **Show in folder**. **Log** at the right end (or `~`, or
Ctrl+Shift+M) opens every message since Blossom started, where you can select
and copy text, copy it all, or save it to a file.

### Settings

Every setting is in `~/.config/blossom/config.toml`. Blossom creates it the
first time it runs, listing every option at its default with a line saying
what it does; remove the `#` in front of one to change it. The app applies
changes you make there while it runs, and writes the choices you make in the
app back to the same file without touching your comments.

### Keys

On Linux the app's own keys take Ctrl+Shift, so plain Ctrl keys are free
for editing (Emacs keys such as Ctrl+A, Ctrl+E and Ctrl+K are on by default;
**Settings → Editor** turns them off). On macOS they take ⌘. Quitting
(Ctrl+Q, ⌘Q or closing the window) writes every unsaved edit first.

| Action             | Linux            | macOS |
|--------------------|------------------|-------|
| Capture a note     | Ctrl+Shift+N     | ⌘N    |
| Edit the section   | Ctrl+Shift+E     | ⌘E    |
| Open a folder      | Ctrl+Shift+O     | ⌘O    |
| Paste an image     | Ctrl+Shift+V     | ⌘V    |
| Agenda             | Ctrl+Shift+A     | ⇧⌘A   |
| Search             | Ctrl+Shift+F     | ⇧⌘F   |
| Settings           | Ctrl+,           | ⌘,    |
| Show/hide sidebar  | Ctrl+\\          | ⌘\\    |
| Message log        | Ctrl+Shift+M or ~ | ⇧⌘M or ~ |
| Undo / redo        | Ctrl+Z / Ctrl+Shift+Z | ⌘Z / ⇧⌘Z |
| Quit               | Ctrl+Q           | ⌘Q    |

## Licence

MIT, see [LICENSE](LICENSE).
