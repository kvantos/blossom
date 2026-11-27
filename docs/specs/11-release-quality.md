# S11 Releases, packaging and quality

Status: **Ongoing**.

## Goal
Installable builds for Linux and macOS from one `Makefile`, continuous checks, fuzzing on stable Rust, and periodic code reviews.

## Requirements
- R1 `make`, `make install`, `make check`, `make dist|deb|appimage|dmg` are the build paths; CI runs `make check` on Linux and macOS.
- R2 A `v*` tag builds a draft GitHub release with every package and `SHA256SUMS`.
- R3 Fuzz targets run on stable Rust; the minimal corpus is replayed under Valgrind.
- R4 Code reviews are recorded with their fixes.

## Tasks
- [x] `blsm` name-clash check: the user found no `blsm` binary or package on crates.io, AUR, Debian or Homebrew (2026-11-24).
- [x] rowan/nom upgrade in the orgize fork (before packaging): rowan 0.17, nom 8 (see `crates/orgize/UPSTREAM.md` patch 7); `cargo update` for the rest. tantivy still pulls nom 7 for its own query grammar.
- [x] Releases (re-scoped with the user 2026-11-24: releases first, then the AUR). A `Makefile` is the one build path (`make`, `make install`/`uninstall` with `PREFIX` (default `~/.local` for a user, `/usr/local` as root; a direct install writes the absolute binary path into the desktop entry)/`DESTDIR`, `dist`, `deb`, `appimage`, `dmg`, `check`); `install` never runs cargo, so `sudo make install` leaves no root-owned files. `.github/workflows/release.yml` builds on a `v*` tag (tag must match the Cargo version) and attaches to a **draft** release: Linux `.tar.gz`, `.deb` and AppImage (built in an `ubuntu:22.04` container, glibc 2.35), Arch `.pkg.tar.zst` (makepkg in `archlinux:base-devel` from `packaging/arch/PKGBUILD`), and two unsigned macOS `.dmg`s (arm64, x86_64; deployment target 11.0), plus `SHA256SUMS`. "Run workflow" builds the same artifacts without a release. App id `io.github.kvantos.Blossom` (desktop entry, AppStream metainfo, Wayland app id, window icon); icon `assets/blossom.svg` with PNGs from `make icons`. Licence is MIT only (the user's choice; Cargo said "MIT OR Apache-2.0"). appimagetool 1.9.1 pinned by SHA-256.
- [ ] AUR: publish `packaging/arch/PKGBUILD` (fill in the tarball's sha256sum) from the user's AUR account. *On hold (user, 2026-11-24): distribute as GitHub releases for now; no patch release needed for the `~/Notes` welcome change.*
- [ ] Flatpak / Flathub, macOS signing and notarization: later, need the user's accounts.
- [x] Semantic search: planned with the user and built in Phase 7 (released in 0.2.0).
- [x] Fuzzing on stable (asked 2026-11-25; the user doesn't want nightly). No cargo-fuzz: the `fuzz/` crate keeps `libfuzzer-sys` (its C++ built with the system compiler, fuzz build only), and `make fuzz` builds it with cargo-fuzz's coverage flags (`-Cpasses=sancov-module` and the `sanitizer-coverage` options, all stable) minus `-Zsanitizer`, the nightly part; `--target <host>` keeps them off build scripts. Targets: `roundtrip`, `splice` (orgize) and `document` (blossom-core: `Document` splices and one of 20 edits against a fresh parse, a refused edit leaves the text alone, render and highlight). `make fuzz [FUZZ=… SECS=…]`, `make fuzz-all`, `make fuzz-repro FUZZ=… CRASH=…`; corpus in `fuzz/corpus/<target>` seeded from the test fixtures, failures in `fuzz/artifacts/<target>/` (both git-ignored), builds in `fuzz/target`. CI's `fuzz` job runs each for 60 s on Linux and uploads failures. Checked: coverage grows (`document` reaches about 5,500 edges in 20 s) and a planted panic is saved and fails the run.
- [x] Memory errors without AddressSanitizer (2026-11-25; ASan needs `-Zsanitizer`, nightly, and the user chose Valgrind over `RUSTC_BOOTSTRAP=1`). `make fuzz-merge` keeps `fuzz/corpus/min/<target>`: libFuzzer's `-merge=1` copies an input in only when it adds coverage, so it grows with coverage, not time, and nothing is deleted; `make fuzz` seeds from it too. `make fuzz-valgrind` merges, then replays that set once under Valgrind memcheck (`--error-exitcode=99 --exit-on-first-error=yes --leak-check=no`) from a separate build without coverage instrumentation (`fuzz/target/replay`): libFuzzer's comparison hooks copy whole registers, padding included, and Valgrind reported that as "use of uninitialised value" in `highlight_line`. This catches reads and writes outside an allocation, of freed or of uninitialised memory in any code, dependencies' `unsafe` included; unlike ASan it misses overflows into a neighbouring allocation or on the stack. On Arch, Valgrind fetches glibc's symbols through debuginfod (it failed until the system was upgraded: the server only has current glibc builds); CI installs `valgrind libc6-dbg`, caches only the minimal corpus and runs `make fuzz-valgrind` after fuzzing. Checked: a planted 8-byte heap over-read passes silently in the plain build and is reported by both builds under Valgrind; the replay of about 6,300 inputs is clean and takes 85 s.
- [x] First bug found by fuzzing (CI's fuzz job, 2026-11-25, starting from an empty corpus): `Document::append_line` panicked when the heading's (or the intro's) text ended in a multi-byte letter (`кофе`, `café`, Arabic, emoji): `after_content` looked up the line of the content's last byte, inside the letter. The app uses it to link attachments, pasted images and new diagrams, so attaching to such a note crashed. Fixed (it uses the content's end, a char boundary on the same line); regression cases in `capture::tests::append_lines`.

## Design

Order agreed with the user on 2026-11-24: dependency upgrade, then Linux packages, then semantic search (planned first).

A code review with the user (vault, core edits, index, semantic, app saving, blsm); the orgize fork, the diagram editor and view code were not reviewed.
- [x] `NoteIndex::open` empties only a folder that is an index (our meta file, or tantivy's `meta.json` + `.managed.json`) or empty apart from `semantic/`; anything else is `IndexError::NotAnIndex`. Before, `blsm --index-dir DIR` deleted DIR's contents.
- [x] Closing waits for saves merged during the final flush: `App::flushes` counts unanswered `Flush`es, and while closing (or switching vaults) every save the UI sends is followed by a `Flush`. Opening another folder with unsaved edits flushes first and opens on `Flushed`; a conflict cancels it with a message.
- [x] `blsm archive|refile FILE:LINE` with LINE past the end is an error ("the file has N lines"), not the first heading.
- [x] The watcher sends an empty batch ("re-list everything") for notify's rescan notices and errors, e.g. an inotify queue overflow.
- [x] `Vault::same_file` (components, then device + inode): refile and archive treat `n//a.org` or a differently cased name of the same file as one file, instead of copying the heading and failing on the stale source.
- [x] State notes from a heading without a keyword leave the old state blank, as Emacs does (was `""`).
- [x] The `xdg-open`/`open` child is waited for on a thread (no zombies).
- [x] The worker keeps at most 16 revisions per path in its save chain.
- [x] The vector store's temporary file is unique per process and save, and removed when a save fails.
- [x] Archive locations follow Emacs (user's choice, 2026-11-25): the file is relative to the source file's folder and `%s` is its bare name, so `#+ARCHIVE: archive.org::` in `projects/acme.org` goes to `projects/archive.org`; `~/…` and absolute paths work when they point into the vault; anything outside it is refused. Departure from Bloom (vault root); the two agree for files at the root and for the default `%s_archive::`. A bare name still gets `.org` (Bloom's rule).
- [x] Second review (orgize fork, diagram editor): the fork's patches hold, and a stable-toolchain fuzzer (scratch, not in the repo; 388k inputs: round trip, incremental splice vs fresh parse, render, highlight, HTML) found nothing. Every keystroke re-parses the whole file (about 5 ms at 50 KB, 19 ms at 200 KB, 106 ms at 1 MB): fine for normal notes, slow for huge ones; not changed.
