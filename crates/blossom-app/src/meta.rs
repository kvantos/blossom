//! The metadata panel over a heading: keyword, priority, tags as chips
//! with suggestions, and SCHEDULED / DEADLINE with a date picker (spec
//! S14 R5, R7–R12). The read view, the section editor and capture share
//! it; the app sends its edits to the open file's heading or to the
//! capture entry's first heading.

use blossom_core::{Heading, PlanningKind, Timestamp};
use chrono::{Datelike, Days, Months, NaiveDate, NaiveTime, Weekday};
use iced::widget::{Column, button, column, container, pick_list, row, text, text_input};
use iced::{Element, Fill, Theme};

use crate::app::{Field, Message, dim, with_hint};
use crate::style::{self, Chip};

/// "None" in the keyword and priority pickers (UX review F2).
pub const NONE: &str = "None";

/// Most tag suggestions shown.
const SUGGESTIONS: usize = 8;

/// The panel's text fields and open picker.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Inputs {
    /// The tag being typed (the heading's tags are chips).
    pub tag_draft: String,
    /// Why the last character typed was refused.
    pub tag_hint: Option<&'static str>,
    /// The highlighted suggestion, moved with ↑ and ↓.
    pub tag_pick: Option<usize>,
    /// SCHEDULED, as typed or shown.
    pub scheduled: String,
    /// DEADLINE, as typed or shown.
    pub deadline: String,
    /// The open date picker.
    pub picker: Option<DatePicker>,
}

impl Inputs {
    /// The fields for heading `h` (or empty).
    #[must_use]
    pub fn of(h: Option<&Heading>) -> Inputs {
        h.map_or_else(Inputs::default, |h| Inputs {
            scheduled: h
                .planning
                .scheduled
                .as_ref()
                .map_or_else(String::new, in_words),
            deadline: h
                .planning
                .deadline
                .as_ref()
                .map_or_else(String::new, in_words),
            ..Inputs::default()
        })
    }
}

/// A date as people write it (S14 R13, UX review F1): `Sat 28 Nov 2026`,
/// `Sat 28 Nov 2026 09:30–10:00`; a repeater or warning cookie follows
/// after a dot, as org writes it (`· +1w -2d`). A range or an inactive
/// stamp keeps org's own form.
#[must_use]
pub fn in_words(ts: &Timestamp) -> String {
    if ts.range_end.is_some() || !ts.active {
        return ts.format();
    }
    let mut s = ts.date.format("%a %-d %b %Y").to_string();
    if let Some(t) = ts.time {
        s.push_str(&t.format(" %H:%M").to_string());
        if let Some(e) = ts.end_time {
            s.push_str(&e.format("–%H:%M").to_string());
        }
    }
    // The cookies, exactly as org writes them.
    let org = ts.format();
    let inner = org.trim_start_matches('<').trim_end_matches('>');
    let cookies: Vec<&str> = inner
        .split_whitespace()
        .filter(|w| w.starts_with(['+', '-', '.']) && w.len() > 1)
        .collect();
    if !cookies.is_empty() {
        s.push_str(" · ");
        s.push_str(&cookies.join(" "));
    }
    s
}

/// [`in_words`] read back into org's form, `<2026-11-28 Sat 09:30 +1w>`;
/// `None` when `s` isn't written that way. The weekday may be left out.
#[must_use]
pub fn from_words(s: &str) -> Option<String> {
    let (main, cookies) = s.split_once('·').map_or((s, ""), |(m, c)| (m, c));
    let words: Vec<&str> = main.split_whitespace().collect();
    // Weekday optional: `Sat 28 Nov 2026` or `28 Nov 2026`.
    let start = usize::from(words.first().is_some_and(|w| w.parse::<u32>().is_err()));
    let date_words = words.get(start..start + 3)?;
    let date = NaiveDate::parse_from_str(&date_words.join(" "), "%d %b %Y").ok()?;
    let mut org = format!("<{}", date.format("%Y-%m-%d %a"));
    if let Some(time) = words.get(start + 3) {
        let (from, to) = time
            .split_once(['–', '-'])
            .map_or((*time, None), |(a, b)| (a, Some(b)));
        let from = NaiveTime::parse_from_str(from, "%H:%M").ok()?;
        org.push_str(&from.format(" %H:%M").to_string());
        if let Some(to) = to {
            let to = NaiveTime::parse_from_str(to, "%H:%M").ok()?;
            org.push_str(&to.format("-%H:%M").to_string());
        }
    }
    if words.len() > start + 4 {
        return None;
    }
    for c in cookies.split_whitespace() {
        org.push(' ');
        org.push_str(c);
    }
    org.push('>');
    Some(org)
}

/// The month calendar under a date field (R7).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DatePicker {
    /// The field it fills.
    pub field: Field,
    /// The highlighted day (moved by the keyboard, R9); its month is shown.
    pub day: NaiveDate,
    /// An optional time, `HH:MM`.
    pub time: String,
}

impl DatePicker {
    /// A picker for `field` on `current` (its date and time), else today.
    #[must_use]
    pub fn open(field: Field, current: Option<&Timestamp>, today: NaiveDate) -> DatePicker {
        DatePicker {
            field,
            day: current.map_or(today, |t| t.date),
            time: current
                .and_then(|t| t.time)
                .map_or_else(String::new, |t| t.format("%H:%M").to_string()),
        }
    }

    /// Moves the highlight by `days` (negative: back).
    pub fn step_days(&mut self, days: i64) {
        let d = if days < 0 {
            self.day.checked_sub_days(Days::new(days.unsigned_abs()))
        } else {
            self.day.checked_add_days(Days::new(days.unsigned_abs()))
        };
        if let Some(d) = d {
            self.day = d;
        }
    }

    /// Moves the highlight by `months`.
    pub fn step_months(&mut self, months: i32) {
        let n = Months::new(months.unsigned_abs());
        let d = if months < 0 {
            self.day.checked_sub_months(n)
        } else {
            self.day.checked_add_months(n)
        };
        if let Some(d) = d {
            self.day = d;
        }
    }

    /// The stamp for `day`: `old` with its date and time changed (so a
    /// repeater or warning stays), else a new active one. A time that
    /// doesn't read as `HH:MM` leaves the time off.
    #[must_use]
    pub fn stamp(&self, day: NaiveDate, old: Option<&Timestamp>) -> Timestamp {
        let mut ts = old.cloned().unwrap_or_else(|| Timestamp::new(day, true));
        ts.date = day;
        ts.active = true;
        ts.range_end = None;
        let time = NaiveTime::parse_from_str(self.time.trim(), "%H:%M").ok();
        if time != ts.time {
            ts.end_time = None;
        }
        ts.time = time;
        ts
    }
}

/// A picker message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PickerMsg {
    /// Open (or close, when open) the picker for a field.
    Toggle(Field),
    /// Show the month `n` months on.
    Month(i32),
    /// Choose a day.
    Day(NaiveDate),
    /// The time field.
    Time(String),
    /// Clear the date (R8).
    NoDate,
    /// Close without a change.
    Close,
}

/// Whether `c` may be in an org tag (R12).
#[must_use]
pub fn tag_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '@' | '#' | '%')
}

/// Whether `c` ends a tag being typed (R10): Enter is the field's submit.
fn separator(c: char) -> bool {
    matches!(c, ',' | ' ' | ':' | '\t')
}

/// What typing `value` into the tag field does: the tags it finishes (a
/// separator was typed), what stays in the field, and whether a character
/// was refused (then nothing changes).
pub fn type_tags(value: &str) -> Result<(Vec<String>, String), ()> {
    if value.chars().any(|c| !tag_char(c) && !separator(c)) {
        return Err(());
    }
    let mut parts: Vec<&str> = value.split(separator).collect();
    let rest = parts.pop().unwrap_or_default().to_string();
    let done = parts
        .into_iter()
        .filter(|p| !p.is_empty())
        .map(String::from)
        .collect();
    Ok((done, rest))
}

/// Tags from `all` (tag, uses; most used first) for the draft: those
/// starting with it, then those containing it, any case, leaving out the
/// heading's own, at most [`SUGGESTIONS`] (R11).
#[must_use]
pub fn suggestions(all: &[(String, usize)], draft: &str, have: &[String]) -> Vec<String> {
    let d = draft.trim().to_lowercase();
    if d.is_empty() {
        return Vec::new();
    }
    let fresh = |t: &&(String, usize)| !have.iter().any(|h| h.eq_ignore_ascii_case(&t.0));
    let lower = |t: &(String, usize)| t.0.to_lowercase();
    let starts = all
        .iter()
        .filter(fresh)
        .filter(|t| lower(t).starts_with(&d) && lower(t) != d);
    let inside = all
        .iter()
        .filter(fresh)
        .filter(|t| !lower(t).starts_with(&d) && lower(t).contains(&d));
    starts
        .chain(inside)
        .take(SUGGESTIONS)
        .map(|t| t.0.clone())
        .collect()
}

/// Everything the panel shows.
pub struct Panel<'a> {
    /// The heading (a copy: capture's is parsed for each view).
    pub heading: Heading,
    /// Keyword choices (the file's), without "—".
    pub keywords: Vec<String>,
    /// The fields.
    pub inputs: &'a Inputs,
    /// The notes folder's tags, most used first.
    pub tags: &'a [(String, usize)],
    /// The first day of the week, for the calendar.
    pub week_start: Weekday,
    /// Today.
    pub today: NaiveDate,
}

/// The panel.
pub fn view<'a>(p: &Panel<'a>) -> Element<'a, Message> {
    let h = &p.heading;
    let mut keywords = vec![NONE.to_string()];
    keywords.extend(p.keywords.iter().cloned());
    let mut priorities: Vec<String> = [NONE, "A", "B", "C"].map(String::from).to_vec();
    if let Some(x) = h.priority.as_ref().filter(|x| !priorities.contains(x)) {
        priorities.push(x.clone());
    }
    let top = row![
        text("Status").size(12).style(dim),
        with_hint(
            pick_list(
                keywords,
                Some(h.keyword.clone().unwrap_or_else(|| NONE.to_string())),
                Message::SetKeyword
            )
            .text_size(13)
            .padding([3, 8]),
            "The status: TODO, DONE… or none",
        ),
        text("Priority").size(12).style(dim),
        with_hint(
            pick_list(
                priorities,
                Some(h.priority.clone().unwrap_or_else(|| NONE.to_string())),
                Message::SetPriority
            )
            .text_size(13)
            .padding([3, 8]),
            "The priority: A is the highest",
        ),
        text("Tags").size(12).style(dim),
        tags(p),
    ]
    .spacing(8)
    .align_y(iced::Center);
    let mut col = column![top].spacing(6);
    if let Some(hint) = p.inputs.tag_hint {
        col = col.push(text(hint).size(12).style(danger));
    }
    let have = &h.tags;
    let found = suggestions(p.tags, &p.inputs.tag_draft, have);
    if !found.is_empty() {
        col = col.push(suggestion_list(&found, p.inputs.tag_pick));
    }
    for (name, field, kind) in [
        ("Scheduled", Field::Scheduled, PlanningKind::Scheduled),
        ("Deadline", Field::Deadline, PlanningKind::Deadline),
    ] {
        let value = if field == Field::Scheduled {
            &p.inputs.scheduled
        } else {
            &p.inputs.deadline
        };
        col = col.push(date_row(name, value, field));
        if let Some(picker) = p.inputs.picker.as_ref().filter(|x| x.field == field) {
            let current = match kind {
                PlanningKind::Deadline => h.planning.deadline.as_ref(),
                _ => h.planning.scheduled.as_ref(),
            };
            col = col.push(calendar(picker, current, p.week_start, p.today));
        }
    }
    col.into()
}

fn danger(theme: &Theme) -> text::Style {
    text::Style {
        color: Some(theme.palette().danger),
    }
}

/// The chips and the field for the next tag (R10).
fn tags<'a>(p: &Panel<'a>) -> Element<'a, Message> {
    let mut r = row![].spacing(4).align_y(iced::Center);
    for t in &p.heading.tags {
        r = r.push(
            container(
                row![
                    text(t.clone()).size(12),
                    button(text("×").size(12))
                        .on_press(Message::TagRemove(t.clone()))
                        .padding([0, 3])
                        .style(button::text),
                ]
                .spacing(2)
                .align_y(iced::Center),
            )
            .padding([0, 0])
            .padding(iced::Padding {
                left: 6.0,
                ..iced::Padding::ZERO
            })
            .style(|theme| style::chip(theme, Chip::Tag)),
        );
    }
    r.push(
        text_input(
            if p.heading.tags.is_empty() {
                "Type a tag, then Enter"
            } else {
                "Add a tag"
            },
            &p.inputs.tag_draft,
        )
        .id(TAG_INPUT)
        .on_input(|v| Message::Input(Field::Tags, v))
        .on_submit(Message::Apply(Field::Tags))
        .size(13)
        .padding([3, 6])
        .width(180),
    )
    .wrap()
    .into()
}

/// The tag field's widget id.
pub const TAG_INPUT: &str = "meta-tag-input";

fn suggestion_list<'a>(found: &[String], pick: Option<usize>) -> Element<'a, Message> {
    let items = found.iter().enumerate().map(|(i, t)| {
        button(text(t.clone()).size(12))
            .on_press(Message::TagPick(t.clone()))
            .padding([2, 8])
            .style(style::row(pick == Some(i)))
            .into()
    });
    container(
        row![text("Use:").size(12).style(dim)]
            .extend(items)
            .spacing(4)
            .align_y(iced::Center),
    )
    .padding(iced::Padding {
        left: 40.0,
        ..iced::Padding::ZERO
    })
    .into()
}

fn date_row<'a>(name: &'a str, value: &'a str, field: Field) -> Element<'a, Message> {
    row![
        text(name).size(12).style(dim).width(70),
        text_input("2026-11-24, today, +3d — Enter sets, empty clears", value)
            .on_input(move |v| Message::Input(field, v))
            .on_submit(Message::Apply(field))
            .size(13)
            .padding([3, 6])
            .width(Fill),
        with_hint(
            button(crate::icons::view(&crate::icons::CALENDAR, 16.0, false))
                .on_press(Message::Picker(PickerMsg::Toggle(field)))
                .padding([3, 8])
                .style(button::text),
            "Pick a day from a calendar (arrows move, Enter picks, Esc closes)",
        ),
    ]
    .spacing(6)
    .align_y(iced::Center)
    .into()
}

/// The month around the picker's day: ‹ November 2026 ›, the weekdays
/// from `week_start`, six weeks of days (R7).
fn calendar<'a>(
    p: &DatePicker,
    current: Option<&Timestamp>,
    week_start: Weekday,
    today: NaiveDate,
) -> Element<'a, Message> {
    let first = p.day.with_day(1).unwrap_or(p.day);
    let back = first.weekday().days_since(week_start);
    let start = first
        .checked_sub_days(Days::new(u64::from(back)))
        .unwrap_or(first);
    let chosen = current.map(|t| t.date);
    let head = row![
        button(text("‹").size(14))
            .on_press(Message::Picker(PickerMsg::Month(-1)))
            .padding([2, 8])
            .style(button::text),
        text(first.format("%B %Y").to_string())
            .size(13)
            .width(130)
            .center(),
        button(text("›").size(14))
            .on_press(Message::Picker(PickerMsg::Month(1)))
            .padding([2, 8])
            .style(button::text),
        button(text("Today").size(12))
            .on_press(Message::Picker(PickerMsg::Day(today)))
            .padding([2, 8])
            .style(button::text),
        text_input("Time, e.g. 09:30", &p.time)
            .on_input(|v| Message::Picker(PickerMsg::Time(v)))
            .size(12)
            .padding([2, 6])
            .width(110),
        button(text("No date").size(12))
            .on_press(Message::Picker(PickerMsg::NoDate))
            .padding([2, 8])
            .style(button::text),
        button(text("Close").size(12))
            .on_press(Message::Picker(PickerMsg::Close))
            .padding([2, 8])
            .style(button::text),
    ]
    .spacing(4)
    .align_y(iced::Center);
    let names = row((0..7u64).map(|i| {
        let d = start.checked_add_days(Days::new(i)).unwrap_or(start);
        text(d.format("%a").to_string())
            .size(11)
            .style(dim)
            .width(36)
            .center()
            .into()
    }));
    let mut weeks = Column::new().spacing(2);
    for w in 0..6u64 {
        let days = (0..7u64).map(|i| {
            let d = start
                .checked_add_days(Days::new(w * 7 + i))
                .unwrap_or(start);
            let marks = DayMarks {
                other: d.month() != first.month(),
                highlighted: d == p.day,
                chosen: Some(d) == chosen,
                today: d == today,
            };
            button(text(d.day().to_string()).size(12).center().width(Fill))
                .on_press(Message::Picker(PickerMsg::Day(d)))
                .width(36)
                .padding([3, 0])
                .style(move |theme: &Theme, status| day_style(theme, status, marks))
                .into()
        });
        weeks = weeks.push(row(days).spacing(2));
    }
    container(column![head, names, weeks].spacing(4))
        .padding(8)
        .style(style::modal)
        .into()
}

/// How a calendar day is marked.
#[derive(Clone, Copy)]
#[allow(clippy::struct_excessive_bools)] // four independent marks
struct DayMarks {
    /// In the month before or after.
    other: bool,
    /// The keyboard's highlight.
    highlighted: bool,
    /// The field's current date.
    chosen: bool,
    /// Today.
    today: bool,
}

fn day_style(theme: &Theme, status: button::Status, m: DayMarks) -> button::Style {
    let DayMarks {
        other,
        highlighted,
        chosen,
        today,
    } = m;
    let p = theme.extended_palette();
    let mut s = button::Style {
        text_color: if other {
            p.background.strong.text.scale_alpha(0.5)
        } else {
            p.background.base.text
        },
        border: iced::Border {
            radius: 4.0.into(),
            width: if today { 1.0 } else { 0.0 },
            color: p.primary.base.color,
        },
        ..button::Style::default()
    };
    if chosen {
        s.background = Some(p.primary.base.color.into());
        s.text_color = p.primary.base.text;
    } else if highlighted || matches!(status, button::Status::Hovered) {
        s.background = Some(p.primary.weak.color.scale_alpha(0.5).into());
    }
    if highlighted && chosen {
        s.border.width = 2.0;
        s.border.color = p.background.base.text;
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typing_tags() {
        // S14 R10, R12.
        assert_eq!(type_tags("home"), Ok((vec![], "home".to_string())));
        assert_eq!(
            type_tags("home,"),
            Ok((vec!["home".to_string()], String::new()))
        );
        assert_eq!(
            type_tags("home, errand x"),
            Ok((
                vec!["home".to_string(), "errand".to_string()],
                "x".to_string()
            ))
        );
        assert_eq!(
            type_tags("@work_2#%"),
            Ok((vec![], "@work_2#%".to_string()))
        );
        assert_eq!(type_tags("a-b"), Err(()));
        assert_eq!(type_tags("a.b"), Err(()));
    }

    #[test]
    fn suggests_known_tags() {
        // S14 R11.
        let all: Vec<(String, usize)> = [("work", 9), ("homework", 5), ("home", 3), ("garden", 1)]
            .map(|(t, n)| (t.to_string(), n))
            .to_vec();
        assert_eq!(suggestions(&all, "", &[]), Vec::<String>::new());
        assert_eq!(suggestions(&all, "WO", &[]), ["work", "homework"]);
        assert_eq!(suggestions(&all, "ho", &[]), ["homework", "home"]);
        assert_eq!(suggestions(&all, "ho", &["home".into()]), ["homework"]);
        assert_eq!(suggestions(&all, "home", &[]), ["homework"], "not itself");
    }

    #[test]
    fn dates_in_words_and_back() {
        // S14 R13.
        let ts = |s: &str| Timestamp::parse(s).unwrap();
        for (org, words) in [
            ("<2026-11-28 Sat>", "Sat 28 Nov 2026"),
            ("<2026-11-28 Sat 09:30>", "Sat 28 Nov 2026 09:30"),
            (
                "<2026-11-28 Sat 09:30-10:00>",
                "Sat 28 Nov 2026 09:30–10:00",
            ),
            ("<2026-11-28 Sat +1w -2d>", "Sat 28 Nov 2026 · +1w -2d"),
            (
                "<2026-11-28 Sat 07:00 .+1d>",
                "Sat 28 Nov 2026 07:00 · .+1d",
            ),
        ] {
            assert_eq!(in_words(&ts(org)), words);
            assert_eq!(from_words(words).as_deref(), Some(org), "{words}");
        }
        // Org's own form stays for ranges and inactive stamps.
        assert_eq!(in_words(&ts("[2026-11-28 Sat]")), "[2026-11-28 Sat]");
        assert_eq!(
            from_words("28 Nov 2026").as_deref(),
            Some("<2026-11-28 Sat>")
        );
        assert_eq!(from_words("tomorrow"), None);
        assert_eq!(from_words("2026-11-28"), None);
    }

    #[test]
    fn the_picker_moves_and_keeps_repeaters() {
        // S14 R7, R9.
        let d = |y, m, day| NaiveDate::from_ymd_opt(y, m, day).unwrap();
        let today = d(2026, 11, 27);
        let mut p = DatePicker::open(Field::Deadline, None, today);
        assert_eq!(p.day, today);
        p.step_days(7);
        assert_eq!(p.day, d(2026, 12, 4));
        p.step_days(-1);
        p.step_months(-1);
        assert_eq!(p.day, d(2026, 11, 3));
        let old = Timestamp::parse("<2026-11-01 Sun 09:00 +1w>").unwrap();
        let p = DatePicker::open(Field::Deadline, Some(&old), today);
        assert_eq!(p.time, "09:00");
        let ts = p.stamp(d(2026, 11, 30), Some(&old));
        assert_eq!(ts.format(), "<2026-11-30 Mon 09:00 +1w>");
        let mut p = p;
        p.time = String::new();
        assert_eq!(p.stamp(d(2026, 11, 30), None).format(), "<2026-11-30 Mon>");
    }
}
