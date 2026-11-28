# S10 Settings, config file and themes

Status: **Done** (0.2.0–0.3.0).

## Goal
One commented config file that both people and the app edit, a Settings panel that applies changes at once, and themes and fonts for different tastes.

## Requirements
- R1 `~/.config/blossom/config.toml` is created on first launch with every option, its default and a description, as comments.
- R2 Changes made in the GUI are written back keeping the user's comments and order; hand edits apply while the app runs.
- R3 The notes folder chosen on first launch is remembered.
- R4 Themes Blossom, Solarized and Gray, each light and dark, following the system by default; every theme's text contrast is at least 4.5:1.
- R5 Fonts and sizes for note text and for the editor.
- R6 The Settings panel has sections: Appearance, Editor, Notes, Search, Agenda.

### From the UX review (2026-11-28, [review](../reviews/2026-11-28-ux.md))
- R7 *(UX review F7, F10)* Secondary buttons get an outline style distinct from disabled ones, used the same way in every toolbar.
- R8 *(UX review F15)* The Settings dialog is up to 80 % of the window high, so a section rarely scrolls.
- R9 *(UX review F16)* Each Settings section has "Reset to defaults" (S17 R14).
- R10 *(UX review F17)* Each colour choice shows a small swatch of its accent and background.

### Fixed along the way (2026-11-28)
- Changing a setting in the panel now also updates the app's copy of the file, so a later hand edit or Reset that brings a setting back to its default isn't taken for "no change".

## Tasks
- [x] Colours Blossom (pink, default), Solarized, Gray, each light and dark; mode Follow system (default), Light, Dark (`style::Colours`, `style::ModeChoice`, `style::theme(colours, mode)`).
- [x] The app remembers the choice in `settings.toml` in the data folder (`settings.rs`); config.toml stays hand-edited, the app never writes it.
- [x] "Appearance…" panel (sidebar footer and welcome screen), radio buttons, applies at once, Esc closes.
- [x] Screenshot hook: `BLOSSOM_THEME` takes `light|dark` or `solarized-`/`gray-` + `light|dark`; `BLOSSOM_SCREENSHOT_APPEARANCE=1` opens the panel.
- [x] Fonts (asked 2026-11-25): a font and size (10–28 px) for the note text (default sans 15 px) and for the editor (default monospace 14 px), from the installed fonts (`fonts.rs`, `fontdb`; monospaced listed first for the editor). Only the note text changes; the outline, sidebar and buttons keep the app's font. Code in notes uses the editor font. The capture editor uses the editor font.

- [x] One config file (changes the Phase 8 rule "the app never writes config.toml", user 2026-11-26): `~/.config/blossom/config.toml` is created on first launch with every option, its default and a one-line description as comments. The app reads it, applies hand edits while it runs (file watching), and writes changes made in the GUI back with `toml_edit`, keeping the user's comments and order. `settings.toml` is read once, moved into it, then deleted. The notes folder chosen on first launch is saved there (native folder picker), so later launches open it.
- [x] Settings panel: appearance and fonts (from the Appearance panel), notes folder, semantic search model (choose, download with progress, server address and model). Opens from "Settings…" at the bottom of the sidebar and Ctrl+, (Cmd+, on macOS) until the top bar exists.
- [x] Settings panel: top bar labels (Appearance section, `[appearance] top_bar_labels`).
- [x] Settings panel: Emacs keys (Editor section, `[editor] emacs_keys`).
- [x] Settings panel, rest: agenda (week start, working hours, extra time zones). Arrives with the agenda item below.
- [x] UX review fixes (2026-11-28) → R7
- [x] UX review fixes (2026-11-28) → R8, R9, R10

## Design

Agreed with the user 2026-11-25: more than the pink, for other tastes.

- Solarized uses its canonical colours with blue as the accent; body text is base01 in light and base1 in dark (base00/base0 are too faint for long reading). Gray is neutral greys with a slate-blue accent.
- A test checks every theme's text contrast is at least 4.5:1.
- Fonts: iced needs `'static` family names, so each chosen name is interned (leaked once). The editor's highlighter carries the family in each highlight (`editor::Mark`), because iced's format callback is a plain `fn`. The font list is read on first opening the panel, in a task.
- `settings.toml` (`colours = "gray"`, `mode = "dark"`, `read_font`, `read_size`, `editor_font`, `editor_size`; sizes clamped); a missing or broken file gives the defaults (a broken one is reported on stderr). Written via temp file + rename.

Notes from the config file:
- `blossom_vault::config::edit` edits the text, never re-renders it: a value already set is replaced in place (its value span from `toml_edit::Document`); one only mentioned as `# key = …` (as in the first-launch file, `edit::TEMPLATE`) is set by uncommenting that line; anything else goes at the end of its table. Unsetting comments the line out. A change that wouldn't parse as a `Config` isn't written, nor is anything into a file that doesn't parse. Written via temp file + rename, following a symlink.
- Appearance is `[appearance]` (`colours mode read_font read_size editor_font editor_size`); a bad value gives the default with a status message. A font back to the default is commented out.
- `settings.toml` is migrated at startup (values the config already sets win; defaults aren't written), then deleted.
- A folder opened from the GUI (welcome screen, picker, Ctrl+O) is written as `vault` (`~/…` under home); `blossom DIR` isn't. The config folder is watched; a hand edit applies appearance at once, opens a new `vault`, and reopens the vault (keeping the open file) when other options changed. A file that doesn't parse is reported and the settings in use stay.
- The Settings panel (`settings_panel.rs`) has sections on the left. Choices write to the config at once and are applied right away (`App::write_config` reloads it; the watcher then finds nothing new). The server fields apply with Enter or Apply, since a `[semantic]` change reopens the vault. "Download now" starts the meaning thread if no search by meaning has yet, and shows the search screen's progress. A build without `builtin-model` offers only a server. `api_key_env` stays in the file only. Screenshot hook: `BLOSSOM_SCREENSHOT_SECTION=notes|search`.
