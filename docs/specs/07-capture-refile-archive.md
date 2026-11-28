# S07 Capture, refile and archive

Status: **Done; review fixes open** (0.2.0–0.3.0). Follow-up work: [S13](13-items-across-files.md).

## Goal
Add new entries quickly from templates, and move headings to another place or to the archive, with Undo.

## Requirements
- R1 Capture templates follow org-capture's placeholders and targets (file top/bottom, under a heading, date tree).
- R2 Capture opens the normal editor on the filled template; saving files the entry, cancelling discards it.
- R3 Refile and archive follow Emacs's rules for where things go and can be undone.
- R4 `blsm` and the app share the same operations (`blossom_vault::ops`).

### From the UX review (2026-11-28, [review](../reviews/2026-11-28-ux.md))
- R5 *(UX review F3)* The template picker shows template names only ("Note", "TODO", "Journal"); the `blsm` key is in its hint.

## Tasks
- [x] Capture templates (`%U %t %^{prompt} %?`; file top/bottom, under heading, date tree).
- [x] Refile and archive with undo.

- [x] Capture opens the normal editor on the filled-in template (cursor at `%?`) instead of the small panel; saving files the entry, cancelling discards it.
- [ ] UX review fixes → R5

## Design

- Capture (`blossom_core::capture`, from Bloom's `PlaceholderExpander`/`CaptureInserter`): `%t %T %u %U %^{prompt} %? %cursor %date %time %year %month %day %clipboard %(id) %%`; targets top, bottom, under a heading (by `:ID:`/`:CUSTOM_ID:`, else outline path; first or last child; a non-heading entry joins the heading's body), date tree (day/week/month, matched by date part, inside a heading or at top level). Entries are re-levelled like org-capture. English month/day names, as in timestamps.
- Templates are `[[capture]]` tables in `config.toml` (`key name file target heading id first tree template`); without any, three built-ins: `n` Note and `t` TODO at the bottom of the inbox, `j` Journal in a date tree of `journal.org` (Bloom puts its TODO template in `tasks.org`). `blsm capture -t KEY [--set PROMPT=TEXT] TEXT` (TEXT goes where `%?` is).
- Archive (`blossom_core::archive`, from Bloom's `ArchiveLocation`/`ArchiveProperties`): nearest `:ARCHIVE:` property, file drawer, `#+ARCHIVE:`, then config `archive` (default Emacs's `%s_archive::`, so `a.org` archives to `a.org_archive`, which the vault doesn't list, as in Emacs). The file resolves from the source file's folder, as in Emacs (changed 2026-11-25, see "Review fixes"). Missing heading path is created; `ARCHIVE_TIME/FILE/OLPATH/CATEGORY/TODO` are stamped. No auto-archive on done yet.
- `blossom_vault::ops`: capture, complete, refile, archive and `restore` (undo), shared by `blsm` and the app. Headings are named by index + title (a mismatch is refused as "moved"); the destination file is written before the source; undo restores only files still holding exactly what the operation wrote (a created file is deleted). New CLI: `blsm archive FILE:LINE`, `blsm refile FILE:LINE (FILE | FILE:LINE)`.
- App: "Agenda" (Ctrl/Cmd+Shift+A) and "Capture…" (Ctrl/Cmd+N) in the sidebar; Refile… and Archive in the read view. Agenda boxes, capture, refile and archive run as worker `Op`s after writing waiting saves; the open file then adopts the new disk text. A notice bar reports the result with Undo. The capture panel and refile picker take the main area instead of floating: iced's `stack` layer dropped the text editor's text.
- Screenshot hook: `BLOSSOM_SCREENSHOT_AGENDA=1`, `BLOSSOM_SCREENSHOT_CAPTURE=1`.

- Capture in the editor (`capture_editor.rs`): capture takes the main area beside the sidebar with the section editor's widget, bindings (Emacs keys, list continuation, Ctrl+Shift+V) and font; the editor messages go to capture while it is open. Above it: where the entry goes, the template picker, the prompts, Discard and Save. Ctrl/Cmd+Enter (new `Command::Save`; in a section it finishes editing like Esc) files the entry; Esc discards it, but once something was typed the first Esc only warns ("Press Esc again…"), and typing clears the warning; Esc while it saves does nothing; a failed save keeps the entry. The entry isn't in a file yet, so it has its own undo history (typing joins steps as in sections); paste there is text only (no file to attach an image to). Pressing Capture while it is open keeps the entry. The Capture icon is highlighted while it is open. Kill, yank and list continuation moved to `editor::{kill, yank, enter}` over any `Content`, shared by both editors.
