# S00 Foundations

Status: **Agreed** (decisions final unless the user says otherwise). Every other spec follows this one.

## Goal
Blossom is a desktop org-mode note-taking app (`blossom`) and command-line tool (`blsm`) for macOS and Linux, modelled on the Android app Bloom. Your `.org` files stay the truth; Emacs, git and Syncthing keep working on the same files.

## Requirements
- R1 The `.org` files are the only real state. Any index or cache can be deleted and rebuilt from them.
- R2 Parsing is lossless: `parse(x).to_org() == x`, byte for byte.
- R3 Edits are text splices (replace a range, re-parse), never a re-render of the whole document.
- R4 Other programs may change files at any time. Changes are found by mtime+size and file watching, and Blossom never silently overwrites them.
- R5 Simple for end users: works with no configuration; every option has a sensible default.
- R6 The quality gate in "Quality rules" passes before anything counts as done.

## Details

### Decisions
- **Product:** Blossom, a desktop org-mode note-taking app for macOS and Linux, modeled on the Android app Bloom. The command-line tool is `blsm`. No mobile.
- **Language:** Rust only. Core, CLI and GUI all in Rust.
- **GUI:** iced (0.14).
- **Org parser:** a fork of orgize, copied into the workspace so upstream changes can't affect us.
- **Search:** tantivy. File watching: notify. CLI: clap.
- **Founding rules** (from Bloom's `docs/architecture.md`):
  1. The `.org` files are the only real state. Any index or cache can be deleted and rebuilt from them.
  2. Parsing is lossless: `parse(x).to_org() == x`, byte for byte.
  3. Edits are text splices (replace a range and re-parse), never a re-render of the whole document.
  4. Other programs (Emacs, Syncthing, git) can change files at any time. Detect changes by mtime+size and file watching.
- **Images:** linked with `[[file:...]]`.
- **Diagrams:** drawn in a built-in canvas and stored as a pair of files side by side: `flow.excalidraw` (the source, Excalidraw's JSON, which Excalidraw tools can also edit) and `flow.svg` (generated from it). Notes link to the `.svg`, so Emacs, GitHub and any viewer show it; Blossom finds the source by name. Commit both. *(Revised 2026-11-24 with the user; it replaced "one `.svg` with the shape data embedded".)*
- **Distribution:** outside the Mac App Store.
- **Semantic search:** optional, `blsm search --semantic plain words` and a "By meaning" switch in the app's search screen; plain words are enough, Orgzly filters optional. Embeddings come from a built-in pure-Rust model (candle; English `bge-small-en-v1.5` by default, `multilingual-e5-small` as an option, downloaded once on first use) or an OpenAI-compatible server (e.g. Ollama). Vectors live beside the index, rebuildable. *(Agreed 2026-11-24 with the user; spec S09.)*
- **Summaries and answers:** the built-in language models run in llama.cpp (C++, MIT), shipped with Blossom as a program of its own; an exception to "Rust only" for its speed and for graphics cards. *(Agreed 2026-12-30 with the user; spec S36.)*
- **Reference material (read-only, never modify):**
  - Bloom (Kotlin Android app, Apache-2.0) at `/home/kvantos/Projects/bloom`, commit `11e0ce1de0f4925303994c3733471413fc80c69b` (2026-11-18). Key docs: `docs/architecture.md`, `docs/search-syntax.md`, `docs/tasks-and-events.md`, `docs/terminology.md`. Key code: `app/src/main/java/com/rrajath/grove/org/OrgParser.kt`, `OrgMutations.kt`.
  - orgize upstream (MIT) at `/home/kvantos/Projects/orgize`, commit `5f26c94dcec2a33b37b1c880ace053b29b5d021e` (2024-07-22), version `0.10.0-alpha.10`.
- **Environment:** x86_64 Arch Linux, stable rustc/cargo, no rustup or nightly.

### Workspace layout
```
blossom/
├── Cargo.toml              # [workspace], resolver 3, shared lints and dependency versions
├── CLAUDE.md               # points to docs/specs/README.md
├── docs/specs/             # the specs: this file, one per feature, README index
├── crates/
│   ├── orgize/             # forked parser (MIT), publish = false
│   ├── blossom-core/       # our org API on top of orgize
│   ├── blossom-vault/      # folder access, file watching, ignore list, revisions
│   ├── blossom-index/      # tantivy index and query language
│   ├── blossom-semantic/   # embeddings and vector store (semantic search)
│   ├── blossom-import/     # emails and documents to Org entries, no file I/O (S20, 2026-11-30)
│   ├── blsm/               # CLI binary (clap)
│   └── blossom-app/        # iced GUI binary
└── fuzz/                   # libFuzzer targets, run on stable (`make fuzz`)
```

### Quality rules
- Our crates use edition 2024. The orgize fork stays on edition 2021 and is exempt from our strict lints.
- Workspace lints: `unsafe_code = "deny"` (was `forbid`; the user allowed it in `blossom-app/src/quit.rs` only, 2026-11-27, for the C `atexit` hook that saves on macOS Quit); clippy `unwrap_used`, `expect_used`, `panic`, `todo`, `dbg_macro` deny (tests may unwrap); `clippy::pedantic` warn.
- Must pass `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` (with and without `--all-features`, and `-p blsm -p blossom-app --no-default-features`), `cargo test --workspace --all-features` (`make check`, CI).
- Reviewable code: plain structs/enums, clone rather than complex lifetimes, no clever generics or macros, doc comments on public items.
- `blossom-core` does no file I/O. Only `blossom-core` imports `orgize`.
