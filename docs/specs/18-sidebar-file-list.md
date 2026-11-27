# S18 Sidebar file list: sorting and "Show more"

Status: **Done** (user, 2026-11-27; built 2026-11-27). Builds on [S04](04-app-shell.md).

## Goal
With one file per project, the file list gets long. Sorting and a shortened list keep the files you use at hand.

## Requirements
- R1 A sort control at the top of the file list: **Last changed** (newest first) or **Name** (A–Z, folders first, as now). The choice is remembered per notes folder (`state.toml`). Default: **Name** (user, 2026-11-27).
- R2 "Last changed" uses the file's modification time on disk, so edits from Emacs or Syncthing count too, and the order updates when files change.
- R3 When the list doesn't fit the sidebar, it shows as many files as fit, then a **Show more (12)** row. Clicking it shows the whole list with a scrollbar; **Show less** at its end goes back. The open file is always among those shown.
- R4 Folders: under "Name" they stay as they are (folders, expandable). Under "Last changed" the list is flat, each file showing its folder in grey (`work/` `garden`), since a folder has no single change time.

## Design
- The worker's `FileInfo` gets `modified: SystemTime` (the vault already reads mtime for revisions). `tree::rows` takes a `Sort`.
- "Fits" is measured with `responsive` around the list: rows are a fixed height (`SIDEBAR_ROW`, 28 px; folder rows count too), so the count is `(height - padding) / (row + spacing)`; one row goes to "Show more". The open file replaces the last row shown when it would be hidden.
- Possible later: number-aware name order (`proj-2` before `proj-10`); today names sort as text.

## Tasks
- [x] `modified_ns` in `FileInfo` (from the vault's revision); `Sort` in `tree::rows`; flat list with folder prefix → R1, R2, R4
- [x] Sort picker under the folder name ("By name" / "Last changed"), remembered per folder in `state.toml` (`file_sort`, only when not by name) → R1
- [x] Show more (N) / Show less; the open file always shown (`tree::cut`) → R3
- [x] Tests: `tree::tests` (flat newest-first order, cut-off), `app::tests::the_file_order_is_remembered_per_folder`; checked by screenshot with 28 files

## Open questions
None.

## Decisions
- 2026-11-27 (user): sort by last update or by name; "Show more" when the list doesn't fit, expanding to the full list with a scrollbar. No "Recent files".
