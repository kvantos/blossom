# S17 UX review: screenshots, scripted walkthroughs, guidelines

Status: **Done** (user, 2026-11-27; tools, first review and first walkthroughs done 2026-11-28).

## Goal
Check Blossom's usability regularly and repeatably. Screenshots of every screen are judged against known rules, and scripted walkthroughs of real tasks show where a new user would get stuck. The findings become requirements in the feature specs.

## Requirements
### 1. Screenshot review
- R1 `make screens` saves a screenshot of every main screen, in light and dark and in each theme, to `target/screens/` using the existing `BLOSSOM_SCREENSHOT*` hooks: welcome, outline + read view, editor, capture, agenda (week, month, quarter, year, card, file menu), search (words, meaning), settings (each section), new file, diagram editor, and the message log (S12).
- R2 Each review judges the screenshots against Nielsen's 10 heuristics and the guidelines below, and writes the findings into `docs/reviews/YYYY-MM-DD-ux.md`. Each finding gives the screen, the heuristic, what's wrong, the severity (0–4, Nielsen's scale) and a proposed fix. Fixes are copied into the feature specs as requirements.

### 2. Scripted walkthroughs
- R3 A walkthrough is a plain text script of steps that the app runs on itself: `BLOSSOM_SCRIPT=docs/walkthroughs/todo-with-deadline.txt blossom DIR`. Steps: `click "Capture"` (a button by its label or hint), `type "Buy milk"`, `key ctrl+shift+e`, `wait 300ms`, `shot add-todo-3` (a screenshot), `expect file inbox.org contains "DEADLINE: <"`, `expect result "Seed list"` (a search result, within 60 s), `quit`. Drags: `drag "Heading"`, `over file "inbox.org"` or `over heading "Title"`, `drop` (three steps so a `shot` can show the drag in flight), and `drag 100,80 to 240,160` on the diagram canvas, in its pixels.
- R4 The script runner works through the app's own messages and widget ids, so it needs no system tools, works on X11, Wayland and macOS, and runs in CI with the tiny-skia renderer. A step that can't be done (no such button) stops the run with a clear error and a screenshot.
- R5 Walkthroughs to start with: add a TODO with a deadline; capture a note into a project file; move an item to another file; find a note by meaning and open it; draw a diagram with a labelled box and an arrow; change the theme; undo an archive.
- R6 Each walkthrough also reports a count of clicks and key presses, so a change that makes a task take more steps is noticed.

### 3. More principles to apply (beyond Nielsen)
- R7 These are checked in each review and become requirements where they find gaps:
  - **Fitts's law:** common targets are big and close; small icon-only buttons get labels (S14 R2).
  - **Hick's law / progressive disclosure:** show the common actions and put rare ones behind "More…" (for example Archive and Diagram next to Edit).
  - **Recognition over recall:** pickers and suggestions instead of typed syntax (dates, tags: S14; query examples in search: S09).
  - **Feedback within 100 ms / 1 s / 10 s:** instant response; a busy sign after 1 s; progress with steps after 10 s (S12 R7).
  - **Forgiveness:** every destructive action has Undo; ask "Are you sure" only when it can't be undone.
  - **Consistency:** the same action looks and is named the same everywhere (one icon set, one hint style, one word: "Move to…", not "Refile" in one place and "Move" in another).
  - **Accessibility:** contrast (text 4.5:1, icons 3:1), everything reachable by keyboard with a visible focus ring, never colour alone.
  - **Plain language:** words a non-Emacs user knows ("notes folder", not "vault"; "Move to…", not "Refile"), with the org term in the hint for those who know it.

### 4. From the Haiku Human Interface Guidelines (`~/Documents/Haiku_design_software.html`, 2006)
Still useful, applied to Blossom. Each line notes where it already holds or which spec takes it up.
- R8 **Common / uncommon / rare tasks:** list Blossom's tasks in the three groups (first review), and give common ones (read, write, capture, find, tick a TODO) the biggest and nearest controls. Rare ones (archive settings, time zones) stay in Settings.
- R9 **Everyday language:** see R7, plain language. Review all labels against it, for example "By meaning" (good) and "Refile" (S13 renames it).
- R10 **Don't expose the implementation:** no limits or terms that come from the code (index, embedding, vault) in the GUI.
- R11 **Plenty of feedback:** S12 (message log, steps of long work).
- R12 **Make errors hard:** disable a button until it can work and say why in its hint, instead of an error after pressing (tag characters, S14 R12; file names, already in S04).
- R13 **Handle errors gracefully; user data is always kept:** already a founding rule (stale-write guard, conflict merge, `.unsaved-` copies). Error messages say what happened in everyday words and what to do (S12 R8).
- R14 **Forgiving:** undo everywhere, already in S05 and S07; check the diagram editor and Settings too (Settings: a "Reset to defaults" per section, as Haiku advises for settings that apply at once).
- R15 **Mouse vocabulary:** single click selects, double click opens or edits, right-click gives a context menu, left-drag moves things, middle-drag pans. Avoid modifier+drag as the only way (S15 R4 offers Space and middle-drag as well). Right-click menus: agreed (user, 2026-11-27), specified in [S19](19-context-menus.md).
- R16 **Standard shortcuts:** keep the system's meanings. Ctrl+Z/Shift+Z, Ctrl+Q and Ctrl+, already follow them. Where Blossom differs because of the Emacs keys (Ctrl+F, Ctrl+N), the hint shows the Ctrl+Shift form.
- R17 **Settings windows:** sensible defaults, changes apply at once, plain words, no needless options. Add "Reset to defaults" (R14).
- R18 **Alerts:** no "Are you sure?" except for data that can't be recovered; buttons are named for their action ("Keep mine", "Use the disk version"), never Yes/No. Already true; keep it in the review list.
- R19 **Ellipsis:** a label ends with "…" only when it asks for more input before acting ("Move to…", "Save…"), not otherwise ("Archive"). Check all labels.
- R20 **Drag and drop feedback:** show what is dragged and highlight where it can be dropped (S13 R6).
- R21 **Recently used files:** not wanted (user, 2026-11-27). Sorting the file list by last change and "Show more" (S18) cover finding files instead.
- R22 **Don't depend on a particular font:** fonts are chosen from what's installed, with fallbacks (S10). Check the layout at 10 px and 28 px sizes in the review.
- Outdated for Blossom: BMessage settings, Deskbar, replicants, BFS attributes, Translation Kit. Org files and TOML already play those parts.

## Design
- Script runner: new `script.rs`, built only in debug builds or with feature `script` (so release builds don't carry it). It parses steps into `Step` values, then an iced `Subscription` feeds `Message`s after each frame. `click "Label"` resolves through a table that each view fills with `(label, hint, Message)` for its buttons (the same table gives tooltips, so labels and hints stay in one place). Screenshots use the existing `shot.rs` path. Runs headless with `ICED_BACKEND=tiny-skia` and, on Wayland, `env -u WAYLAND_DISPLAY` (see S06's note).
- How Claude takes part on Arch Linux: Claude Code can't see or drive the desktop on Linux (computer use runs in the Claude desktop app on macOS and Windows), but it can run `make screens` and walkthrough scripts through the terminal and read the PNGs they save. That makes the scripted runner the dependable route. A second, optional route for unscripted exploration on Hyprland: `grim` (screenshots) with `ydotool` or `wtype` (input) and `hyprctl` (window focus). These are system packages and `ydotool` needs a root daemon, so only with the user's go-ahead.

## Tasks
- [x] `make screens` (`scripts/screens.py`): 24 screens × 6 themes on a fresh demo folder with dates around today, isolated config/data/cache; `THEMES=` and `SCREENS=` pick some. The welcome screen is captured too (the hook now fires with no folder) → R1
- [x] First review: [`docs/reviews/2026-11-28-ux.md`](../reviews/2026-11-28-ux.md), 22 findings (none above severity 2), each copied into its feature spec as a requirement with an open task → R2, R7–R22
- [x] Script runner (`script.rs`, steps listed in its module docs; `App::script_step`), click/key counts, failure screenshot and exit code 1; `make walkthroughs` (`scripts/walkthroughs.py`) → R3, R4, R6
- [x] First walkthroughs in `docs/walkthroughs/`: todo-with-deadline, capture-into-project, move-to-file, undo-archive, find-by-words, change-theme; all pass → R5
- [x] Drag steps (2026-11-28): heading drags go through the app's own pointer messages; canvas drags through the canvas's own press, move and release code (`draw::gesture`, using iced's `Action::into_inner`), so they draw, select, move and snap as a person's would; `type` also writes into the diagram's text box. Walkthroughs `drag-to-reorganise` (S13 R6, R10) and `draw-a-diagram` (a labelled box, an arrow, a move, save) → R3, R5
- [x] `find-by-meaning` (2026-11-28): "vegetables to sow in spring" finds *Seed list*, which shares none of those words. New step `expect result "Title"` waits up to 60 s for a search result. A script with `# needs: meaning model` gets links to the models already in your Blossom data folder and a config that picks one, so a run downloads nothing; with no model it is skipped, not failed → R5
- [x] Right-click menus → R15 (done in S19)
- [x] Reset to defaults → R14, R17 (S10 R9 from the review)

## As built (2026-11-28)
- `click "Label"` goes through one table of labels in `App::click_message` rather than a table each view fills: simpler, and a label missing from it fails loudly. Labels that clash are told apart: `Undo` is the note's, `Undo (message line)` the message line's.
- The script runner is compiled in every build but only reads `BLOSSOM_SCRIPT` in debug builds (`cfg!(debug_assertions)`).
- Walkthroughs follow the system's light or dark mode (`BLOSSOM_THEME` belongs to the screenshot hook).
- Known limitation: in screenshots taken by a walkthrough after the note editor or capture opened mid-run, the editor's text is missing, although the text is there (the `expect` steps see it in the files, and screenshots from the start-up hook show it). It looks like the renderer quirk noted in S04/S05 for window screenshots. To check in the real app: the editor shows its text after a tag or date is set from the panel.
- Each walkthrough reports, e.g., `todo-with-deadline: passed in 5 clicks and 15 key presses`; the counts are the baseline for R6.

## Open questions
None.

## Decisions
- 2026-11-27 (user): script runner in debug builds only; right-click menus yes (S19); no Recent files.
- 2026-11-27 (inbox): review screenshots against Nielsen's heuristics; find a way to do task walkthroughs on Arch; suggest more principles; take what is useful from the Haiku guidelines.
