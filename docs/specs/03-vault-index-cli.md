# S03 Vault, index and `blsm`

Status: **Done** (0.1.0).

## Goal
Safe access to a folder of org files, a fast rebuildable search index with Bloom's query language, and a command-line tool on top.

## Requirements
- R1 The vault lists `.org` files recursively (skipping dot-folders, `.stversions` and ignore-file entries), writes atomically, keeps CRLF, and refuses a write when the file changed since it was read.
- R2 File changes from other programs are reported (debounced) and `.sync-conflict-*` files are detected.
- R3 The index lives in the cache folder, updates incrementally by revision and can always be rebuilt; narrowed search equals a full scan.
- R4 The query language follows Bloom's `docs/search-syntax.md`.
- R5 `blsm search|agenda|capture|todo|index --rebuild|ls|archive|refile` work, with `--json` output.

## Tasks
- [x] Vault: recursive `.org` walk (skip dot-folders, `.stversions`), ignore file (`.orgzlyignore`/`.blsmignore`), `mtime:size` revisions, parse cache, atomic writes preserving CRLF, stale-write guard, `.sync-conflict-*` detection, debounced notify watcher.
- [x] Index: tantivy per-heading schema; incremental by revision; in the platform cache dir; rebuildable.
- [x] Query language from Bloom `docs/search-syntax.md`.
- [x] `blsm search|agenda|capture|todo|index --rebuild|ls`, `--json`, config `~/.config/blossom/config.toml`.
- [x] CI on Linux and macOS. *(`.github/workflows/ci.yml`; not run yet: the repo has no remote.)*

## Design

- The index only narrows: plain-text terms of 3+ characters are looked up as lower-cased trigrams, then Bloom's matcher (`blossom-index/src/matcher.rs`) decides every result. `tests/index.rs` checks narrowed search equals a full scan on all fixtures.
- The index folder holds a meta file (schema version + keyword settings); any mismatch deletes and rebuilds it.
- Watcher batches are hints to re-list, not exact: a file created inside a brand-new folder may be reported as the folder (inotify race).
- Symlinked folders are not followed (no cycles); symlinked files are.
- `b.NAME` also matches a nested file by its name (`b.home` finds `home/home.org`); Bloom compares the full path only.
- Departures/omissions vs Bloom search: no file-name result rows, no snippets, no intro note, no saved searches (GUI concerns).
- `blsm capture` is a plain "heading at the end of the inbox"; templates come in Phase 5. `blsm agenda` is the `ad.N` view (minus done items unless `--all`); Phase 5 adds Bloom's full agenda rules (repeats ahead for SCHEDULED/DEADLINE, due soon).
- Occurrence logic (`Timestamp::occurrence_covering`, `occurs_between`) moved into core now, as `ad.N` needs it.
- New dependencies: tantivy 0.27, notify 9, clap 4, serde/serde_json, toml 1, directories 6; tempfile for tests.
