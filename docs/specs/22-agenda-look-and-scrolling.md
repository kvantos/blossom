# S22 Agenda: look, today, scrolling

Status: **Agreed** (inbox `~/Notes/blossom.org`, 2026-11-30). Changes [S06](06-agenda.md).

## Goal
The agenda shows the right day, marks working hours and the current week clearly, and each part scrolls on its own.

## Requirements
- R1 **Today is always today.** The agenda, date chips and "Today" button use the current local date and time zone, updated when the date changes (midnight, waking from sleep, a time-zone change). *(Found 2026-11-30: `today` is read once when the app starts, `blossom-app/src/main.rs:118`, so an app left open overnight shows yesterday. The user confirmed it happens after the app was open overnight (2026-11-30).)*
- R2 **Working hours are the highlighted ones.** Hours outside working hours use the plain background. Working hours are a little raised: lighter in dark themes, a light tint in light themes. The same in every theme. *(Now `week.rs::shade` mixes off-hours towards `background.strong`, which is darker in light themes and lighter in dark ones, so in dark themes the off-hours look highlighted.)*
- R3 **Week view scrolling:** the day headers, time-zone columns and the "due"/all-day row stay pinned. Only the hour grid scrolls up and down, and the calendar strip above never moves with it. The Gantt (timeline) area has its own scrollbars in every mode.
- R4 **Quarter view:** the month names are above the months, not below.
- R5 **The current week** has one rounded box around all its days with a 2 px accent border, instead of each day filled separately. **Today** inside it is bold, on a darker shade of the week's colour, with text in a contrasting colour that meets WCAG AA (4.5:1) in every theme.
- R6 *(idea)* In Week view the Gantt chart's day columns line up with the week grid's day columns, the same widths and x positions, so a bar sits under its day.

## Design
- R1: `App::today` is checked by a one-minute tick (`Message::Clock`, a thread-driven stream like the message line's, as the app's executor has no timer). A new date moves `today`, moves the agenda along if it was showing the old today, and re-fetches it. Waking from sleep is caught within a minute.
- R2: `shade(theme, off)`: off → `background.base`; on → `style::mix(base, palette.primary.weak, 0.08)`, checked for contrast in all bundled themes by the existing theme tests.
- R3: split `week_page` into a fixed header `Row` and a `scrollable` grid with the same column widths. The time-zone gutters move into the header and the grid, aligned by fixed widths.
- R5: draw the week as one `container` with a border in the month grid, today as an inner `container`. Colours come from `style::contrast` (new helper, tested).
- R6: the timeline takes the week grid's column widths in Week mode (shared `columns(width, days)` function).

## Tasks
- [x] Refresh today with a clock tick, with a test across midnight (`log::minute_ticker`, `App::new_day`; test `app::tests::the_date_moves_on_overnight`) → R1
- [ ] Working-hours shading in every theme, with screenshots → R2
- [ ] Pinned headers and separate scrolling → R3
- [ ] Month names on top in Quarter view → R4
- [ ] Current week box and today's colours with a contrast test → R5
- [ ] Gantt columns aligned in Week view → R6

## Open questions
1. R6: should Week view keep the Gantt at all, or replace it with bars drawn in the week grid's all-day row (as Google Calendar does)? Until this is answered, the Gantt is kept and lined up with the days.

## Decisions
- 2026-11-30 (user): the wrong date shows after the app was open overnight (R1).
