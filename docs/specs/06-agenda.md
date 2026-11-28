# S06 Agenda

Status: **Done; review fixes open** (0.2.0–0.3.0); R8 added and built 2026-11-27. Layout sketch: [`docs/agenda-sketch.html`](../agenda-sketch.html).

## Goal
See what is planned: an "Ongoing" timeline for things with a start and an end, and a calendar (Week, Month, Quarter, Year) for one-day items.

## Requirements
- R1 Agenda rules follow Bloom (one day per item, events, due soon, repeats ahead), except a heading with both dates is shown as ongoing.
- R2 Views Week, Month, Quarter, Year with previous/next and Today; a 3-month strip in Week and Month.
- R3 The Ongoing timeline shows progress, status, a today line and lateness; it collapses to a one-line summary and remembers that.
- R4 Hovering or focusing an item shows its card; clicking opens the heading; ticking a box completes it.
- R5 Working hours, week start and up to two extra time zones are settings.
- R6 The agenda can be limited to chosen files, remembered per notes folder.
- R7 Everything is reachable by keyboard (Tab, arrows, Enter, Esc).
- R8 *(user, 2026-11-27)* The Week view's hour grid grows with the window and shows the whole day (00:00–24:00) when there is room, since people work across time zones. Hours shrink from 40 px down to 22 px to fit; below that the grid scrolls, opening at the working hours. The month strip, the timeline and the day headers take at most half the height and scroll on their own when longer.

### From the UX review (2026-11-28, [review](../reviews/2026-11-28-ux.md))
- R9 *(UX review F9)* The three-month strip collapses like the timeline (remembered).
- R10 *(UX review F11)* A timeline bar cut by the edge of the days shown is marked there (› at the end, as ‹ at the start).

## Tasks
- [x] Week grid fills the window; whole day when it fits, scroll when not (`week::hour_for`, `agenda::week_page`; checked by screenshot) → R8
- [x] Agenda rules from Bloom (one day per item: scheduled else deadline; bare timestamps are events; due soon; repeats ahead).

- [x] Agenda layout: three interactive sketches (one calendar; timeline on top with calendar below; cards and a list). The user chose the timeline on top with the calendar below (2026-11-26).

- [x] Agenda rebuilt to the chosen layout (sketch: `docs/agenda-sketch.html`):
  - Views Week, Month, Quarter (for quarterly goals) and Year, with previous/next and Today. The 3-month calendar (previous, current, next; days with items get dots in their file's colour) sits on top in Week and Month.
  - "Ongoing" timeline on top, collapsible (collapsed it shows a one-line summary such as "7 ongoing · 2 behind · 1 late"; the state is remembered). Ongoing items are a heading with both SCHEDULED (start) and DEADLINE (end), or an active range `<a>--<b>`. Rows grouped by file; bar fill is progress from the `[n/m]` or `[n%]` cookie, else checkboxes, else child TODOs, else no fill; a today line; a flag at a DEADLINE; a late item gets a red dashed tail to today with "N days late"; a status (On track, Behind, N days left, Starts …, Done).
  - Calendar below with the one-day items (SCHEDULED or DEADLINE alone, active timestamps): Week is an Outlook-style hour grid, Month a day grid, Quarter and Year mini months. Hover (or keyboard focus) shows the title, file, time, the first lines of the body and the org timestamp.
  - Week grid covers 24 hours and opens scrolled to the working hours, which are shaded lighter; the rest is reached by scrolling. Working hours are a setting (default 08:00–20:00).
  - Up to two extra time zones (optional, none by default), each as its own hour column beside the local one, like Outlook; the hover card also gives a timed item's time in those zones. Org timestamps carry no zone, so their times are local. Needs a time zone database crate (e.g. `jiff` or `chrono-tz`): ask before adding.
  - Week start: follow system (default; Linux `LC_TIME` first weekday, macOS the system calendar; Monday when unknown), or Monday, Sunday or Saturday. Used by the agenda and the mini calendars.
  - Departure from Bloom: Bloom shows a heading with both dates on one day only.
- [x] Agenda file filter: all files or a chosen set, from a menu; the choice is remembered.
- [x] Agenda details left from the sketch (user 2026-11-27): week ticks on the Quarter timeline (month labels kept), quarter lines in Year, a flag at a DEADLINE on the bar's end.
- [x] Agenda keyboard (user 2026-11-27): Tab / Shift+Tab and ↑ ↓ move a highlight through the items (timeline bars, then the calendar day by day); Enter shows the item's card, Enter again opens the heading; Esc hides the card, a second Esc clears the highlight.
- [x] UX review fixes (2026-11-28) → R9
- [ ] UX review fixes → R10

## Design

- Week grid sizing (S06 R8, 2026-11-27; replaces "tall enough for the working hours (8 to 14 hours)" below): in Week, the page is the toolbar, then a top part (strip, timeline, day headers and untimed row) in its own scroll box capped at half the height, then the hour grid filling the rest. The grid is built in a `responsive` widget, so it knows its height: `week::hour_for(h) = clamp(h / 24, MIN_HOUR = 22, HOUR = 40)`. It only scrolls at 22 px an hour, so the scroll to the working hours counts with `MIN_HOUR`. Month, Quarter and Year still scroll as one page.

- Agenda (`blossom_index::agenda`, ported from Bloom's `AgendaBuckets` and `dateGroups`): Overdue (past SCHEDULED, else DEADLINE), Due soon (DEADLINE after today within its `-Nd`, else `deadline_warning_days`, default 14), then today and each later day of the window. One day per planned heading; events (bare active stamps) on every day they cover and every repeat; repeating SCHEDULED/DEADLINE previewed on later repeats; SCHEDULED delay `-Nd` hides the plan (and its repeats; `--Nd` only the first). Kept Bloom's quirks: a heading with both dates also shows under Due soon; a delayed heading previews no repeats. `Entry::completion` says what its box does: a task is marked done (repeating if anything repeats), an event with a repeater advances only the stamp that placed it (`Document::advance_event`, new), a plain event has no box.
- `blsm agenda` uses the new layout (sections Overdue / Due soon / days; JSON `{overdue, due_soon, days}`); `blsm search ad.N` keeps Bloom's search agenda as before.

- Agenda (`agenda/`: `mod.rs` place, toolbar, colours and cards; `timeline.rs`; `week.rs`; `month.rs` (strip, month grid, Quarter/Year); `prefs.rs`), built from `blossom_index::calendar` for any range of days (`blsm agenda` keeps `blossom_index::agenda`). Calendar rules: SCHEDULED+DEADLINE or a multi-day range `<a>--<b>` is ongoing; a SCHEDULED or DEADLINE alone, and plain active timestamps (repeats included), are one-day items; an open plan from before today is carried to today marked late (as in Emacs), and its later repeats still show; done headings stay on their dates; a heading shows once a day (its plan wins over its own timestamp). Progress is a new index field (`NoteRecord::progress`, index schema 3): the title's `[n/m]`/`[n%]`, else the body's checkboxes, else child TODO keywords. Status: Done, Starts …, N days late, Behind (progress more than 10 points behind the time gone), On track, else N days left. Each file's colour is its place in the file list (pink, blue, green, amber, violet, teal, round again), so colours stay put from view to view. The worker is asked for the days shown plus the strip's three months (`Request::Agenda(from, to)`) and resends after every change. The whole agenda scrolls as one page; the week's hour grid is its own scroll box tall enough for the working hours (8 to 14 hours) and opens on them, when the agenda opens, the scope changes, or its first data arrive. Timed items take their `10:00-11:00` length (an hour without one), overlapping ones share the width. Items keep the old list's box: a task is marked done (or reopened), a repeating event moves on. Clicking an item opens its heading; hovering shows its card (title, file, when, the time in the other zones, the first body lines, the org timestamp). The scope and the timeline's open/closed state are kept in `state.toml`. Settings: `[agenda] week_start` (system: Linux `locale week-1stday first_weekday` unless `LC_TIME` is C/POSIX, macOS `AppleFirstWeekday`; Monday when unknown), `working_hours = "08:00-20:00"` (whole hours), `time_zones` (IANA names, at most two; chrono-tz, approved 2026-11-27); the Settings panel has an Agenda section (time zones from a searchable list). Config values that can't be read give the default and a message. Screenshot hook: `BLOSSOM_SCREENSHOT_AGENDA=week|month|quarter|year`, `BLOSSOM_SCREENSHOT_SECTION=agenda`. On Wayland the hook's window can stop being redrawn while not on screen (the shot is then the first, empty frame); `env -u WAYLAND_DISPLAY` (XWayland) avoids it.
- Agenda details (2026-11-27): faint tick lines behind the timeline's bars (days in Week, weeks in Month and Quarter with month starts stronger, months in Year with quarter starts stronger); a 4 px mark at a bar's DEADLINE end, in the file's colour, red once late (drawn when the deadline is within the days shown).
- Agenda keyboard (`agenda::targets`, `App::agenda_key`): the order is the timeline's bars (when open), then the days as drawn (Week: up to 4 untimed, then the timed ones; Month: up to 3 a day; Quarter and Year have no items to reach). Tab/↓ forward, Shift+Tab/↑ back, round the ends; a 2 px ring in the accent colour marks the item; Enter shows its card in the agenda's bottom right corner (iced's tooltip can't be opened from code, so this is a layer over the page), Enter again opens the heading; Esc hides the card, then the highlight. Moving to other days, scopes or closing the timeline clears it. Only while nothing else (Settings, capture, refile, the new-file form) is open. Screenshot hook: `BLOSSOM_SCREENSHOT_AGENDA_CARD=N`.

- Agenda file filter: a "All files ▾" / "2 of 4 files" / "No files" button at the end of the agenda's toolbar opens a menu under it (inline, as iced has no popover) with "All files" and a box per file beside its colour dot; Esc or the button closes it. The choice is kept per notes folder in `state.toml` (`agenda_files`: absent means all files, so new files show up; a set lists the files shown; ticking every file goes back to all). The app filters the calendar it has (`Calendar::only`); the worker still sends every file. Screenshot hook: `BLOSSOM_SCREENSHOT_AGENDA_MENU=1`.
