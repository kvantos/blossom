# S29 Agenda week: space for the ongoing items and the calendar

Status: **Done** (inbox `~/Notes/blossom.org`, 2026-12-29). Changes [S06](06-agenda.md) R8 and [S22](22-agenda-look-and-scrolling.md) R3, R6.

## Goal
See as many ongoing items (the Gantt bars) and as much of the day as the window allows, without scrolling where it can be avoided.

## Requirements
- R1 The ongoing bars get the height all their rows need, as long as the hour grid keeps its smallest height. Only past that do the bars scroll. (Before: at most four rows or a quarter of the window.)
- R2 The hours shrink to give the bars room, down to a smallest hour that is still readable. While the whole day fits there is no scrollbar beside it. In a window too low even for that, the grid scrolls.
- R3 The border between the bars and the calendar can be dragged to set another split. It is remembered on this computer. A double click on it returns to automatic (R1).
- R4 A dragged split never pushes the hour grid below its smallest height, nor the bars below one row.

## Design
- One pure function gives the split: `week::split(height, rows, chosen) -> (bars, hour)`.

- `agenda/split.rs` lays the page out: it measures the parts of fixed height first, so the split is exact with any number of time zones and planned items. The smallest hour is 18 px (it was 22). A window too low for the whole day still gives the bars four rows or a quarter of the space.
- An item shows its times under its title only where there is height for both lines.

## Tasks
- [x] The split function and its use (tests `the_bars_get_what_they_need_while_the_day_fits`, `a_dragged_border_stays_in_bounds`; pictures by `snap_agenda`) → R1, R2, R4
- [x] The border: drag, double click, remembered (tests `the_border_drags_and_springs_back`, `the_agenda_moves_remembers_its_layout_and_follows_its_settings`) → R3

## Decisions
- 2026-12-29 (user): plan agreed.
