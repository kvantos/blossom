# S04 App shell: window, top bar, sidebar, startup, quit

Status: **Done** (0.1.0–0.3.0).

## Goal
The `blossom` window: a top bar of icons, a sidebar listing the `.org` files, the open file in the main area, and a background worker that owns the vault so the window never freezes.

## Requirements
- R1 The window never blocks on disk, index or model work; a background worker does it.
- R2 Changes by other programs refresh the views, keeping the selection where possible.
- R3 The top bar has icons for: show/hide sidebar, search field, Agenda, Capture, Import *(user, 2026-12-30)*, Settings, each with a hint naming the action and its shortcut.
- R4 The sidebar lists only the `.org` files, with a "New file" form.
- R5 On startup the last open file opens, else `inbox.org`, else nothing.
- R6 Quitting by any route (close button, Ctrl+Q, ⌘Q, macOS Quit menu) writes waiting edits first.
- R7 A worker that stops on an internal error loses no edits and is restarted.

### From the UX review (2026-11-28, [review](../reviews/2026-11-28-ux.md))
- R8 *(UX review F4)* "Top of file" is listed only when the file's top has text besides `#+` keywords, and is called "Notes at the top".
- R9 *(UX review F5)* The outline's fold control is a 16 px chevron in a 20 px target.
- R10 *(UX review F6)* The sidebar's "Open…" reads "Open folder…".
- R11 *(UX review F8; user, 2026-11-28: changes the default chosen on 2026-11-26)* The top bar shows names under its icons by default; "Icons only" stays a setting.
- R12 *(UX review F20)* The welcome screen says in one line that notes stay plain `.org` files that Emacs, git and Syncthing keep working on; its "Settings…" loses the ellipsis (it asks nothing).

## Tasks
- [x] Notebooks tree, outline with chips, read view.
- [x] Background worker owning vault and index (Task/Subscription); watcher refreshes views.
- [x] Light/dark following system.

- [x] Top bar with icons: show/hide sidebar, a global search field, Agenda, Capture, Settings. Search, Agenda, Capture and Appearance leave the sidebar. Hovering an icon for about a second shows a hint saying what it does and its shortcut. Setting "Top bar labels": none (hints on hover, default), under the icons, or beside them; with labels shown there are no hover hints.
- [x] Sidebar lists only the `.org` files, plus a "New file" button: the user types a name (`.org` is added; optional folder and `#+TITLE:`), the app creates the file and opens it. One file per project or topic is the intended way to organise notes.
- [x] On startup open the last open file, else `inbox.org`, else nothing.

- [x] Quit saves everything (user 2026-11-27): Ctrl+Q (Linux) and ⌘Q quit through the close button's path; macOS's Quit menu item, which ends the process without telling the app, is covered by an exit hook.
- [x] UX review fixes (2026-11-28) → R8, R9, R10, R11
- [x] UX review fixes (2026-11-28) → R12

## Design

Notes from Phase 3:
- `blossom [VAULT]` opens VAULT or `vault` from the shared config (now `blossom_vault::config`, used by `blsm` too); otherwise a welcome screen takes a folder path. No native folder picker yet; it is planned for Phase 4.
- The worker is one thread owning `Vault`, `NoteIndex` and the watcher; the UI talks to it through `worker::Handle` requests and receives `worker::Event`s via `Subscription::run`. Outside edits re-sync the index, refresh the file list and reload the open file, keeping the selection where possible.
- Read view uses `blossom_core::render` (blocks of styled spans built from orgize's tree), so the app never touches orgize. Checkboxes are shown read-only; toggling is Phase 4.
- Light/dark: `iced::system::theme()` / `theme_changes()` pick Blossom's own light or dark palette.
- Links: http(s)/mailto open with the system opener; `file:` links to vault `.org` files open in the app; others (`id:`, images) show "not supported yet".
- Dev hook `BLOSSOM_SCREENSHOT=out.png` (+ `_FILE`, `_HEADING`, `BLOSSOM_THEME`) saves a window screenshot and exits, for checking the UI without a screenshot tool.

- Top bar (`topbar.rs`): its own SVG icons (no icon font), tinted with the theme's text colour; hints are iced tooltips with a 0.9 s delay. The search field is the search screen's (same widget id); typing in it shows the search screen, which keeps only the "By meaning" switch. Hide/show sidebar: Ctrl+\\ (Cmd+\\), not remembered between runs. The sidebar keeps the folder name, "Open…" and the files. No top bar on the welcome screen.
- New file (`newfile.rs`, `ops::new_file_path`, `Vault::create_file`): a form at the bottom of the sidebar, name and optional title. `garden` → `garden.org`, `work/garden` makes the folder; backslashes count as slashes, leading slashes are dropped; `..`, `.` and names starting with a dot (hidden from the list) are refused. The form says live which file it makes or why not (an existing name in any letter case). Creating is an operation (`Op::CreateFile`), so the notice offers Undo, which deletes the file. The title is one `#+TITLE:` line; without one the file is empty. Screenshot hook: `BLOSSOM_SCREENSHOT_NEW_FILE=name`.
- Last open file (`state.rs`): kept per folder (canonical path) in `state.toml` in the data folder, not in `config.toml`: it changes at every file switch and isn't a setting. Losing it only means starting on the inbox (`inbox` from the config). Chosen once, when a folder opens and its file list arrives; not after a worker restart or config reopen (they bring their own file back), nor with the screenshot hook.

- Quit (`quit.rs`, `AppKey::Quit`, `Handle::flush_now`): the close button, the window manager's close and Ctrl+Q all reach `App::close` (write waiting saves, warn once about conflicts, then exit). Quit in macOS's app menu (and ⌘Q, which the menu takes first) calls the system's `terminate:`: winit stops its loop and the process ends without a close request. A C `atexit` hook (registered at start, Unix) asks the worker to write the saves it is holding (typing waits 0.7 s) and waits up to 3 s for the reply; it catches panics, since unwinding out of a C callback aborts. That is the workspace's one `unsafe` (declaring and calling `atexit`), allowed in `quit.rs` only; `unsafe_code` went from `forbid` to `deny` for it (user, 2026-11-27). Ctrl+Q is plain Ctrl on Linux, as in most apps (the editor doesn't use C-q), and works while editing or capturing; capture's unsaved entry is dropped, as with the close button. Not tried on a Mac: the hook's logic is tested on Linux (a waiting save is on disk after `quit::flush`), the macOS path rests on winit's source.

- [x] A worker that stops on an internal error (panic) is reported as `Event::Stopped`: the app writes unsaved edits itself (`App::write_direct`, stale guard; a changed file gets `path.unsaved-YYYYMMDD-HHMMSS` beside it), restarts the worker up to 2 times (`Subscription::run_with` id) and reopens the vault and file; after that, edits are written directly and closing exits. Before, saves were silently dropped and the window couldn't close.
