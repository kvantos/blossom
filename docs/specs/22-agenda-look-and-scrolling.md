# S22 Agenda: look, today, scrolling

Status: **Done** (inbox `~/Notes/blossom.org`, 2026-11-30). Changes [S06](06-agenda.md).

## Goal
The agenda shows the right day, marks working hours and the current week clearly, and each part scrolls on its own.

## Requirements
- R1 **Today is always today.** The agenda, date chips and "Today" button use the current local date and time zone, updated when the date changes (midnight, waking from sleep, a time-zone change). *(Found 2026-11-30: `today` is read once when the app starts, `blossom-app/src/main.rs:118`, so an app left open overnight shows yesterday. The user confirmed it happens after the app was open overnight (2026-11-30).)*
- R2 **Working hours are the highlighted ones.** Hours outside working hours use the plain background. Working hours are a little raised: lighter in dark themes, a light tint in light themes. The same in every theme. *(Now `week.rs::shade` mixes off-hours towards `background.strong`, which is darker in light themes and lighter in dark ones, so in dark themes the off-hours look highlighted.)*
- R3 **Week view scrolling:** the day headers, time-zone columns and the "due"/all-day row stay pinned. Only the hour grid scrolls up and down, and the calendar strip above never moves with it. The Gantt (timeline) area has its own scrollbars in every mode.
- R4 **Quarter view:** the month calendars come first, above the timeline (*the inbox's "list of months on the bottom" was the calendars sitting under the timeline*). Year does the same; its twelve months take the height the timeline leaves.
- R5 **The current week** has one rounded box around all its days with a 2 px accent border, instead of each day filled separately. **Today** inside it is bold, on a darker shade of the week's colour, with text in a contrasting colour that meets WCAG AA (4.5:1) in every theme.
- R6 *(changed 2026-11-30, user: "like Google Calendar does")* In Week view there is no separate Ongoing chart. Each ongoing item (SCHEDULED + DEADLINE, or a date range) is a bar across its days at the top of the week, under the day headers and above "Due & planned", in the same day columns as the hour grid. Items that don't share a day share a row, earliest first, as Google Calendar packs multi-day events. A bar that runs on past the week shows ‹ or "ends 20 Dec ›", a late item keeps its red line to today, and hovering a bar shows its card. Past about four rows the bars scroll on their own. Month, Quarter and Year keep the Ongoing chart.

## Design
- R1: `App::today` is checked by a one-minute tick (`Message::Clock`, a thread-driven stream like the message line's, as the app's executor has no timer). A new date moves `today`, moves the agenda along if it was showing the old today, and re-fetches it. Waking from sleep is caught within a minute.
- R2: `shade(theme, off)`: off → `background.base`; on → `style::mix(base, palette.primary.weak, 0.08)`, checked for contrast in all bundled themes by the existing theme tests.
- R3: split `week_page` into a fixed header `Row` and a `scrollable` grid with the same column widths. The time-zone gutters move into the header and the grid, aligned by fixed widths.
- R5: draw the week as one `container` with a border in the month grid, today as an inner `container`. Colours come from `style::contrast` (new helper, tested).
- R6: the timeline takes the week grid's column widths in Week mode (shared `columns(width, days)` function).

## Tasks
- [x] Refresh today with a clock tick, with a test across midnight (`log::minute_ticker`, `App::new_day`; test `app::tests::the_date_moves_on_overnight`) → R1
- [x] Working-hours shading in every theme (`week::working`; test `working_hours_are_the_marked_ones_in_every_theme`; screenshots light and dark) → R2
- [x] Pinned headers and separate scrolling (`week_page`, `months_page`; the timeline's rows scroll on their own past 20–30 % of the height) → R3
- [x] The months above the timeline in Quarter and Year → R4
- [x] Current week box and today's colours (`month::week_box`, `today_colours`; test `today_reads_well_in_every_theme`) → R5
- [x] Week: ongoing items as bars across their days in the week's head, packed into rows (`timeline::lanes`, `timeline::week_band`; test `spans_that_share_no_day_share_a_row`; checked by screenshot), no chart → R6

## As built (2026-11-30)
- R3: Week is the month strip (it folds), then the pinned head: day headers with time zones, the ongoing bars (R6) and the "Due & planned" row; then the hour grid, the only part that scrolls with the page. Month: strip, timeline (rows past 25 %), the month grid scrolling. Quarter and Year: the months, then the timeline (rows past 30 %).
- R5: the box is drawn under the week's days in each mini month it touches (29–30 in November, 1–5 in December), in Week only; in Month a box on every week of the month said nothing. Today is the accent with the theme's matching text colour, at least 4.5:1 in all six themes.
- R6, first version (replaced the same day): the Week chart was kept and lined up with the grid's day columns. The user then chose Google Calendar's way: the bars in the week itself. The bars use the timeline's own bar (title, progress fill, ‹ and "ends … ›" when cut, the deadline mark, the hover card) and keep keyboard focus; the band is labelled "Ongoing" in the time-zone gutter and scrolls past four rows (or a quarter of the height).

## Decisions
- 2026-11-30 (user): the wrong date shows after the app was open overnight (R1).
- 2026-11-30 (user): Week shows ongoing items as bars in the week, like Google Calendar, instead of a chart (R6).
