# Blossom specs

Blossom is built spec first. Each feature has one spec here. Code changes start from a spec, and the spec changes first when the plan changes. This replaces `docs/PLAN.md`; its phases and notes now live in S00–S11, copied word for word. Older notes and commit messages still say "Phase N"; the table below gives the spec for each phase.

## How we work
1. **Draft.** A new idea (usually a `:blossom:` heading in `~/Notes/inbox.org`) becomes a spec with Status **Draft**. It has a goal, numbered requirements (R1, R2, …) with acceptance criteria, a design, tasks, and **Open questions**.
2. **Agreed.** The user answers the open questions. Answers are written into the spec with the date (*user, 2026-11-27*), and the status becomes **Agreed**. Requirements marked *(proposed)* can be built before that only when they don't depend on an open question.
3. **In progress.** Work runs from the task list. Tick a box when its code, tests and docs are in and `make check` passes. Each task names the requirements it covers (`→ R2`).
4. **Done.** Every requirement is met and has a test, or a note saying why it can't (for example "checked by screenshot").
5. **Changes.** Changing a done feature means editing its spec first (a new requirement or a changed one, with the date), then the code. Decisions in [S00](00-foundations.md) change only with the user's say-so.

What a requirement looks like: *"R3 WHEN a file is selected in the sidebar THEN Capture's TODO and Note templates file the entry at the bottom of that file."* Each one is testable, and a test names the requirement in a comment (`// S13 R3`).

Each spec has these parts: a header with Status and links, then **Goal**, **Requirements**, **Design**, **Tasks**, **Open questions** (until agreed), and **Decisions** (dated).

## Index
| Spec | Area | Status | Was |
| --- | --- | --- | --- |
| [S00](00-foundations.md) | Foundations: product, founding rules, layout, quality rules | Agreed | PLAN §0–2 |
| [S01](01-org-parser.md) | Org parser fork, round-trip tests | Done | Phase 0 |
| [S02](02-core.md) | `blossom-core` document model and edits | Done | Phase 1 |
| [S03](03-vault-index-cli.md) | Vault, index, query language, `blsm` | Done | Phase 2 |
| [S04](04-app-shell.md) | App shell: worker, top bar, sidebar, startup, quit | Done | Phase 3, 9 |
| [S05](05-editor.md) | Note editor, autosave, Emacs keys, formatting toolbar | Done | Phase 4, 9 |
| [S06](06-agenda.md) | Agenda: timeline and calendar | Done | Phase 5, 9 |
| [S07](07-capture-refile-archive.md) | Capture, refile, archive | Done | Phase 5, 9 |
| [S08](08-images-diagrams.md) | Images and diagrams | Done | Phase 6, 9 |
| [S09](09-search.md) | Search and search by meaning | Done | Phase 7 |
| [S10](10-settings-themes.md) | Config file, Settings panel, themes, fonts | Done | Phase 8, 9 |
| [S11](11-release-quality.md) | Releases, packaging, fuzzing, reviews | Ongoing | Later, Review fixes |
| [S12](12-message-log.md) | Message line and message log (replaces the notice bar) | Done | inbox 2026-11-27 |
| [S13](13-items-across-files.md) | New items go to the chosen file; moving items between files | Done | inbox 2026-11-27 |
| [S14](14-editor-toolbar-and-metadata.md) | Editor: toolbar, metadata in capture, date picker, tag chips | Done | inbox 2026-11-27 |
| [S15](15-diagram-editor.md) | Diagram editor: colours, grid, zoom, pan, text on canvas | Done | inbox 2026-11-27 |
| [S16](16-search-results-and-models.md) | Search by meaning: relevance, results view, more models | Done | inbox 2026-11-27 |
| [S17](17-ux-review.md) | UX review: screenshots, scripted walkthroughs, guidelines | Done | inbox 2026-11-27 |
| [S18](18-sidebar-file-list.md) | Sidebar file list: sorting, Show more | Done | user 2026-11-27 |
| [S19](19-context-menus.md) | Right-click menus on headings and files | Done | user 2026-11-27 |
| [S20](20-import-files-and-emails.md) | Import emails, PDFs and documents: original kept, summary and tags | Done | user 2026-11-30 |
| [S21](21-heading-list-sort-filter.md) | Heading list: sort, filter, Note and Journal labels | Done | inbox 2026-11-30 |
| [S22](22-agenda-look-and-scrolling.md) | Agenda: today, working hours, current week, scrolling | Done | inbox 2026-11-30 |
| [S23](23-code-blocks.md) | Code blocks with syntax colours | Done | inbox 2026-11-30 |
| [S24](24-fixes-2026-11-30.md) | Fixes: tag crash, AppImage icon, same folders on macOS, search, settings, top bar | Done | inbox 2026-11-30 |
| [S25](25-review-fixes-v0.4.0.md) | Fixes from the review of v0.4.0…main; `.doc` read without outside programs | Done | review 2026-12-06 |
| [S26](26-small-fixes-2026-12-29.md) | Small fixes: fixed note header, summary model from a folder, indenting | Done | inbox 2026-12-29 |
| [S27](27-select-and-copy.md) | Select and copy text in note view | Done | inbox 2026-12-29 |
| [S28](28-headings-inside-reorder-recent.md) | Headings: add inside, reorder by dragging, recently edited | Done | inbox 2026-12-29 |
| [S29](29-agenda-space.md) | Agenda week: space for the ongoing items and the calendar | Done | inbox 2026-12-29 |
| [S30](30-text-size-per-notebook.md) | Text size per notebook, larger Chinese characters | Done | inbox 2026-12-29 |
| [S31](31-pictures-in-notes.md) | Pictures in notes: insert, read text, share | Done | inbox 2026-12-29 |
| [S32](32-export.md) | Export a heading as Markdown or PDF | Done | inbox 2026-12-29 |
| [S33](33-writing-check.md) | Spelling, grammar and style, through OfflineGloss | Done | inbox 2026-12-29 |
| [S34](34-search-by-meaning-2.md) | Search by meaning: questions, honest results, refresh | Done | user 2026-12-30 |
| [S35](35-answers-from-notes.md) | Answers from your notes | In progress | user 2026-12-30 |
| [S36](36-llama-and-clearer-summaries.md) | Local models through llama.cpp, Gemma 4, clearer summaries | In progress | user 2026-12-30 |

## Suggested order for the drafts
2026-12-29: S26 to S33 in number order, for 0.6.0. S27, S30 and S33 start with a try-out.

2026-11-30: S24 R1–R2 (crash) and S22 R1 (wrong date) first, as bugs; then the rest of S24 and S22 (small, visible); S21; S23; S20 last, in stages (email, then documents with summaries, then OCR), since it is the biggest and needs new dependencies.

Earlier: S13 first (a new item going to the wrong file is a bug; done), then S12 (the other specs report through it), S14, S15, S16, and S17 alongside them (its scripted walkthroughs also test the others).
