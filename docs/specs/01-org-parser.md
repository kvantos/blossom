# S01 Org parser fork and round-trip tests

Status: **Done** (0.1.0).

## Goal
A copy of orgize inside the workspace that reads every org file losslessly, proven by fixtures, property tests and fuzzing.

## Requirements
- R1 `crates/orgize` is a fork of upstream orgize at a pinned commit, with every patch logged in `UPSTREAM.md`.
- R2 Every fixture (Bloom's and our edge cases) round-trips byte for byte; a failure reports the first differing offset.
- R3 An incremental splice gives the same tree as a fresh parse.
- R4 Property tests and fuzz targets (`roundtrip`, `splice`) run on stable Rust.

## Tasks
- [x] 0.1 Workspace `Cargo.toml`, `.gitignore`, `CLAUDE.md`, `docs/PLAN.md`, `git init`. Ask the user before the first commit. *(First commit made 2026-11-23 with user approval.)*
- [x] 0.2 Fork orgize into `crates/orgize` (without `.git/`, `target/`, `wasm/`, `fuzz/`); strip its `[workspace]` and profiles; `publish = false`; keep `rowan 0.15`, `nom 7`; `UPSTREAM.md` with source, commit, and patch log.
- [x] 0.3 `cargo test -p orgize` passes; compiler-required fixes logged in `UPSTREAM.md`.
- [x] 0.4 Bloom fixtures in `crates/blossom-core/tests/fixtures/bloom/` with `ATTRIBUTION.md`.
- [x] 0.5 Own edge-case fixtures in `tests/fixtures/edge/` (empty, no trailing newline, CRLF, mixed EOL, BOM, tabs/trailing ws, unicode/emoji/RTL, intro only, file-level drawer, unclosed drawer, unclosed block, deep nesting, `*bold*` at line start, empty heading, repeaters/warnings/ranges, non-English day names).
- [x] 0.6 Round-trip test `tests/roundtrip.rs`: raw bytes, `to_org() == s`, report first differing offset.
- [x] 0.7 Edit test: deterministic ranges, `replace_range` == naive splice == fresh parse.
- [x] 0.8 proptest grammar-based round-trip and splice properties.
- [x] 0.9 cargo-fuzz targets `roundtrip`, `splice` (run requires nightly via rustup, user approval). *(Targets in `fuzz/`; since 2026-11-25 they run on stable with `make fuzz`, see "Fuzzing on stable" under Later.)*
- [x] 0.10 Round-trip failures fixed in the fork, with regression fixtures. Done when all pass. *(Two fork bugs fixed, see `crates/orgize/UPSTREAM.md` patches 4–5.)*
