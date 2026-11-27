# S12 Message line and message log

Status: **Done** (from inbox, built 2026-11-27). Rewording of messages beyond downloads continues in the S17 review. Replaces the notice bar (Undo / Dismiss) and the status line of [S04](04-app-shell.md).

## Goal
Messages stop popping up over the work. Like Emacs's echo area and `*Messages*` buffer, one quiet line at the bottom shows the latest message, and a log keeps every message for as long as the app runs, so nothing has to be dismissed and nothing is lost.

## Requirements
- R1 A one-line **message line** sits at the bottom of the window, below the main area and the sidebar, and is always there (empty when there is nothing to say). It shows the latest message, which is never cut off without a way to read it all (hover shows the full text; the log has it too).
- R2 A message that can be undone (capture, refile/move, archive, new file, agenda tick, "Use the disk version") has an **Undo** button on the line. Undo works until a newer undoable message replaces it, as now. There is no Dismiss button.
- R3 Messages fade from the line after 8 s (errors after 30 s, or when the user next acts), but stay in the log. A message with Undo stays on the line until the next action, so Undo is still there after a coffee break.
- R4 Every message goes into the **log**: time (`14:03:27`), kind (info, done, warning, error, progress) and text. The log lives while the app runs (in memory, at most 5,000 entries; the oldest go first).
- R5 The log opens and closes with the `~` key (when no text field or editor has focus), with Ctrl+Shift+M (Cmd+Shift+M), and by clicking the message line's log button. It opens as a panel about a third of the window high, above the message line; its height can be dragged.
- R6 In the log you can scroll, select and copy text (Ctrl+C, or "Copy all"), clear it, and save it to a file ("Save…" opens the system's save dialog; default name `blossom-log-YYYYMMDD-HHMMSS.txt`, one line per entry).
- R7 Long-running work logs its steps. For a model download: which server it contacts (`Connecting to huggingface.co…`), each file with its size, progress at every 10 %, the checksum check, success or the error in plain words with a suggestion. Indexing, embedding and saving a merge also log their start, end and counts. The line shows a progress bar while work runs.
- R8 Errors use plain words and say what to do (per the Haiku guidelines in S17): *"Couldn't download the model: huggingface.co didn't answer. Check your internet connection, then press Try again."*
- R9 Messages from config problems, outside changes (`work.org changed on disk; reloaded`), merges, conflicts and worker restarts all go through the log. The conflict banner ("Keep mine" / "Use the disk version") stays a banner, because a choice is needed there.
- R10 *(proposed)* Kinds are colour-coded with the theme's colours (error red, warning amber, done green) plus an icon, so colour isn't the only signal.
- R11 *(proposed)* The log can be filtered by kind and searched (a small filter field in its header).
- R12 *(proposed)* Repeated messages fold together (`Saved work.org ×3`) so a burst of saves doesn't flood the log.

## Design
- New module `log.rs`: `Log { entries: VecDeque<Entry>, open: bool, height: f32 }`, `Entry { at: chrono::NaiveTime, kind: Kind, text: String, undo: Option<Vec<Change>>, count: u32 }`. `App::say(kind, text)` and `App::say_undo(text, changes)` replace every `self.status = Some(..)` and `self.notice = Some(..)`; the line shows the newest entry younger than its timeout (an `iced::time::every(1s)` subscription only while a message is showing).
- Copying: iced's `text` can't be selected, so the log body is a read-only `text_editor` over the log's text (selection, Ctrl+C and scrolling built in; edits are ignored).
- Save: `rfd::AsyncFileDialog::save_file()` (already a dependency); the write happens in a task.
- Download and embedding steps: `meaning::Status` events already carry progress; the download code (`blossom_semantic::download`) gets a step callback (`Step::Connecting(host)`, `File { name, bytes }`, `Verified(name)`), which the meaning thread turns into log entries.
- `~` is ignored while the editor, capture, a text field or the diagram canvas has focus, so typing `~` (org's code marker) still works there. (iced's `keyboard::listen` only reports keys no widget took, so focused fields keep `~` without extra checks; the diagram editor is excluded explicitly.)
- Steps reach the app as `worker::Event::Log(kind, text)`, sent by the meaning thread; embedding start/end and failures are logged by the app from `Event::Meaning` (`App::log_meaning`).
- As built (2026-11-27): `log.rs` holds `Log` (entries, the undoable operation keyed by the entry count so it lapses when a newer message arrives, `clear_line` when a folder opens), `Kind::of` (reads the kind from the text: "Couldn't…" is an error, refusals and conflicts warnings), and `ticker()`. The app has no timer in its executor (iced's `time::every` needs the tokio or smol feature), so `ticker` is a thread sending a tick a second, subscribed only while the line can fade. The line shows a mark (· ✓ ! ✕) in the kind's colour, the text (full text on hover), Undo, and "Log"/"Hide log". The panel is a read-only `text_editor` (edits dropped in `on_log`), rebuilt and scrolled to the end on each message while open.

## Tasks
- [x] Log model, message line, `say`/`done`/`say_undo`; every status and notice moved to it; notice bar and Dismiss removed → R1–R4, R9
- [x] Log panel: `~`, Ctrl+Shift+M (⇧⌘M), Log button, select and copy, Copy all, Clear, Save… → R5, R6
- [x] Log panel height by dragging its top edge (80–900 px, starts at 220) → R5
- [x] Download steps (`blossom_semantic::Step`: connecting, fetching each file with its size, checksum checked, already there; every 10 %; done, stopped), embedding start and end, failures; progress bar on the line → R7
- [x] Download failures in plain words with what to do (`meaning::download_problem`) → R8; the other messages get the same treatment in the S17 review
- [x] Kind marks and colours; folding repeats → R10, R12
- [x] Filter in the log header: words, or a kind (`error`, `warning`, `done`, `info`) → R11
- [x] Tests: `log::tests` (kinds, fading, undo only while newest, folding, cap, text, filter, file name), `keys::tests` (Ctrl+Shift+M), `download::tests` (steps in order), `meaning::tests` (plain-word failures), app tests (undo from the line, long work logged, panel resize and filter). Screenshot hook `BLOSSOM_SCREENSHOT_LOG=1` (sample messages, log open).

## Open questions
1. Should the log also be written to a file on disk (for example `~/.local/state/blossom/blossom.log`, the last 1 MB kept), so a crash or a bug report has it? Proposed: no by default, since the inbox note asks for a log that lives as long as the app does; "Save…" covers bug reports.
2. Fade times: 8 s for messages, 30 s for errors, Undo messages until the next action. Do these feel right?

## Decisions
- 2026-11-27 (inbox): message line and log instead of the pop-up notice; the log opens with `~`, scrolls, copies and saves.
