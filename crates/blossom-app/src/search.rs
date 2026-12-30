//! The search results, for the query in the top bar's field (plain words,
//! or Orgzly filters such as `i.todo t.work`). They take the place of the
//! headings list while searching, and the reading pane beside them shows
//! the result clicked (spec S16 R5–R7). A header says what was searched,
//! with a Words | Meaning switch and ✕; then the matching headings grouped by file, in the
//! index's rank order. Plain words also find a file's intro (the text
//! before its first heading, or all of a file without headings), shown
//! first in its file's group. A result found by its body shows the line
//! that matched. Clicking one opens it.
//!
//! The "By meaning" switch ranks headings by meaning instead (see
//! [`crate::meaning`]): one list, closest first, each with its file. Above
//! it, what that needs or how far it is: the model download, reading the
//! headings, or what went wrong.

use blossom_index::{Note, Query};
use chrono::NaiveDate;
use std::collections::BTreeSet;

use crate::headings::{self, SearchSort, Show, Sort};
use iced::widget::{
    Column, button, column, container, pick_list, progress_bar, row, scrollable, space, text,
};
use iced::{Element, Fill};

use crate::file::Selected;

use crate::app::{Message, bold, chip, dim};
use crate::meaning::Status;
use crate::style::{self, Chip};
use crate::worker::SearchResults;

/// The query field's widget id (in the top bar), for focusing.
pub const INPUT: &str = "search-input";

/// Results shown at most; the rest are counted.
const LIMIT: usize = 200;

/// Examples shown while the field is empty.
const EXAMPLES: [(&str, &str); 5] = [
    ("meeting notes", "headings containing both words"),
    ("i.todo", "tasks in the TODO state"),
    ("t.work", "headings tagged work"),
    ("s.today", "scheduled for today or earlier"),
    ("i.todo t.work", "both: work tasks"),
];

/// Examples shown while the field is empty, by meaning.
const MEANING_EXAMPLES: [(&str, &str); 3] = [
    (
        "ideas for a birthday present",
        "finds gift notes even without those words",
    ),
    ("what to cook this week", "recipes, meal plans, shopping"),
    ("t.work how did the budget talks go", "filters still narrow"),
];

/// What the search pane shows besides the results.
pub struct Pane<'a> {
    /// The query the results are for (what was typed, or the search run
    /// with Enter once the field is cleared).
    pub query: &'a str,
    /// The field still holds the query (it's being typed).
    pub typing: bool,
    /// Earlier searches, newest first (S24 R7).
    pub history: &'a [String],
    /// For the date chips.
    pub today: NaiveDate,
    /// How results are filtered and ordered (S21 R7).
    pub arrange: Arrange<'a>,
    /// The answer to the search, once asked for (S35).
    pub asked: Option<&'a crate::answers::Asked>,
    /// What writes answers.
    pub by: Option<blossom_semantic::Summarizer>,
    /// The language model's download: MB done and in all.
    pub downloading: Option<(u64, u64)>,
}

/// The heading list's filter chips and an order, applied to results
/// (S21 R7).
#[derive(Clone)]
pub struct Arrange<'a> {
    /// The order; `Sort::File` is the search's own (best match first).
    pub sort: Sort,
    /// The filter chips; none shows all.
    pub filter: &'a BTreeSet<Show>,
    /// The keywords that mean "in progress".
    pub in_progress: Vec<String>,
}

impl Arrange<'_> {
    /// `r`'s results, filtered and ordered.
    pub fn shown<'n>(&self, r: &'n SearchResults) -> Vec<&'n Note> {
        headings::arrange(&r.notes, self.sort, self.filter, &self.in_progress)
    }
}

/// The whole search pane. `results` are for the pane's query and the
/// switch (stale ones are dropped before they get here); `None` while
/// waiting for the first. `status` is how search by meaning is getting on.
pub fn view<'a>(
    pane: &Pane<'a>,
    meaning: bool,
    status: Option<&'a Status>,
    results: Option<&'a SearchResults>,
    current: Option<(&'a str, Selected)>,
) -> Element<'a, Message> {
    let input = pane.query;
    let today = pane.today;
    let mode = |label: &'static str, on: bool, hint: &'static str| {
        crate::app::with_hint(
            button(text(label).size(12))
                .on_press(Message::SearchMeaning(label == "Meaning"))
                .padding([2, 10])
                .style(if on { button::primary } else { button::text }),
            hint,
        )
    };
    // The whole query, wrapping (S24 R6). Once the field was cleared, a
    // click puts the query back in it to change it.
    let query = input.trim();
    let title: Element<'a, Message> = if query.is_empty() {
        text("Search").size(16).font(bold()).into()
    } else {
        let words = text(format!("Results for “{query}”"))
            .size(16)
            .font(bold())
            .wrapping(iced::widget::text::Wrapping::WordOrGlyph);
        if pane.typing {
            words.into()
        } else {
            crate::app::with_hint(
                button(words)
                    .on_press(Message::EditQuery)
                    .padding(0)
                    .style(button::text),
                "Change this search",
            )
        }
    };
    let header = row![
        container(title).width(Fill),
        mode(
            "Words",
            !meaning,
            "Find headings with these words (and filters)"
        ),
        mode(
            "Meaning",
            meaning,
            "Find headings about the same thing, even in other words"
        ),
        crate::app::with_hint(
            button(text("✕").size(13))
                .on_press(Message::CloseSearch)
                .padding([2, 8])
                .style(button::text),
            "Back to the file's headings (Esc)",
        ),
    ]
    .spacing(4)
    .align_y(iced::Center)
    .padding([10, 14]);
    let mut parts: Vec<Element<'a, Message>> = Vec::new();
    if query.is_empty() {
        earlier("Recent searches", recent(pane.history), &mut parts);
    } else if pane.typing {
        earlier("Earlier searches", matches(pane.history, query), &mut parts);
    }
    if meaning {
        meaning_view(input, status, results, current, pane, &mut parts);
    } else if input.trim().is_empty() {
        examples(
            "Type words to find headings, or filter:",
            &EXAMPLES,
            &mut parts,
        );
    } else if let Some(r) = results {
        results_view(r, current, today, &pane.arrange, &mut parts);
    }
    let controls = controls(query, &pane.arrange);
    column![
        header,
        controls,
        scrollable(
            Column::with_children(parts)
                .spacing(6)
                .padding(iced::Padding {
                    top: 0.0,
                    right: 14.0,
                    bottom: 14.0,
                    left: 14.0,
                })
        )
        .height(Fill)
        .width(Fill),
    ]
    .into()
}

/// The results in the order they are shown, for ↑ and ↓ (S16 R5).
#[must_use]
pub fn order(r: &SearchResults, arrange: &Arrange<'_>) -> Vec<(String, Selected)> {
    let at = |n: &Note| {
        let sel = if n.record.is_intro() {
            Selected::Intro
        } else {
            Selected::Heading(n.record.heading)
        };
        (n.record.path.clone(), sel)
    };
    let shown = arrange.shown(r);
    if r.meaning {
        return shown.into_iter().map(at).collect();
    }
    group(shown.into_iter().take(LIMIT))
        .into_iter()
        .flat_map(|(_, notes)| notes.into_iter().map(at))
        .collect()
}

/// Whether `n` is the result shown in the reading pane.
fn is_current(n: &Note, current: Option<(&str, Selected)>) -> bool {
    current.is_some_and(|(path, sel)| {
        n.record.path == path
            && match sel {
                Selected::Intro => n.record.is_intro(),
                Selected::Heading(i) => !n.record.is_intro() && n.record.heading == i,
                Selected::Nothing => false,
            }
    })
}

fn examples<'a>(lead: &'a str, list: &[(&'a str, &'a str)], parts: &mut Vec<Element<'a, Message>>) {
    parts.push(text(lead).size(13).style(dim).into());
    for &(q, what) in list {
        parts.push(
            row![
                button(text(q).size(13).font(iced::Font::MONOSPACE))
                    .on_press(Message::SearchInput(q.into()))
                    .padding([2, 6])
                    .style(button::text),
                text(what).size(13).style(dim),
            ]
            .spacing(8)
            .align_y(iced::Center)
            .into(),
        );
    }
}

/// The "By meaning" pane below the field.
fn meaning_view<'a>(
    input: &'a str,
    status: Option<&'a Status>,
    results: Option<&'a SearchResults>,
    current: Option<(&'a str, Selected)>,
    pane: &Pane<'a>,
    parts: &mut Vec<Element<'a, Message>>,
) {
    let (today, arrange) = (pane.today, &pane.arrange);
    if let Some(s) = status
        && let Some(panel) = status_view(s)
    {
        parts.push(panel);
    }
    if input.trim().is_empty() {
        examples(
            "Describe what you're looking for in your own words:",
            &MEANING_EXAMPLES,
            parts,
        );
        return;
    }
    if Query::parse(input).split_text().0.is_empty() {
        parts.push(
            text("Add some words to match by meaning; filters such as t.work only narrow.")
                .size(13)
                .style(dim)
                .into(),
        );
        return;
    }
    let Some(r) = results else { return };
    let reading = matches!(status, Some(Status::Loading | Status::Embedding { .. }));
    if !reading && let Some(line) = absent_line(&r.absent) {
        parts.push(text(line).size(13).into());
    }
    let answer = crate::answers::view(&r.ground, pane.asked, pane.by.as_ref(), pane.downloading);
    // Nothing found: only what is left to do, or an answer asked for.
    if (!r.notes.is_empty() || r.ground.left.is_some() || pane.asked.is_some())
        && let Some(a) = answer
    {
        parts.push(a);
    }
    if r.notes.is_empty() {
        // While reading, the status above says so; results follow.
        if !reading {
            let words = Query::parse(input).split_text().0;
            parts.push(
                text(format!(
                    "Nothing close in meaning to “{words}”. Try other words, or switch to Words."
                ))
                .size(13)
                .style(dim)
                .into(),
            );
        }
        return;
    }
    parts.push(text("Closest first").size(13).style(dim).into());
    let shown = arrange.shown(r);
    if shown.is_empty() {
        parts.push(
            text("Nothing matches the filter")
                .size(13)
                .style(dim)
                .into(),
        );
    }
    for n in shown {
        let line = r
            .notes
            .iter()
            .position(|o| std::ptr::eq(o, n))
            .and_then(|i| r.lines.get(i));
        let line = line.map_or("", String::as_str);
        parts.push(meaning_row(n, line, is_current(n, current), today));
    }
}

/// What search by meaning needs or is doing; `None` once it is ready.
pub fn status_view(status: &Status) -> Option<Element<'_, Message>> {
    let note = |s: String| text(s).size(13).style(dim);
    let panel: Element<'_, Message> = match status {
        Status::Ready => return None,
        Status::NeedsDownload { model, mb } => column![
            text(format!(
                "Search by meaning finds notes about the same thing, even when they \
                 use other words. It needs the {model} model, a one-time download of \
                 {mb} MB; after that everything runs on this computer."
            ))
            .size(13),
            button(text(format!("Download ({mb} MB)")).size(13))
                .on_press(Message::DownloadModel)
                .padding([4, 12])
                .style(button::primary),
        ]
        .spacing(8)
        .into(),
        Status::Downloading { done, total } => column![
            row![
                note(format!("Downloading the model: {done} of {total} MB")),
                button(text("Cancel").size(12))
                    .on_press(Message::CancelDownload)
                    .padding([2, 8])
                    .style(crate::style::outline),
            ]
            .spacing(10)
            .align_y(iced::Center),
            bar(*done, *total),
        ]
        .spacing(6)
        .into(),
        Status::Loading => note("Loading the model…".into()).into(),
        Status::Embedding { done, total } => column![
            note(format!(
                "Reading your notes for meaning: {done} of {total} parts. \
                 Results get better as it goes."
            )),
            bar(
                u64::try_from(*done).unwrap_or(u64::MAX),
                u64::try_from(*total).unwrap_or(u64::MAX)
            ),
        ]
        .spacing(6)
        .into(),
        Status::Failed(e) => column![
            text(format!("Search by meaning isn't working: {e}")).size(13),
            button(text("Try again").size(13))
                .on_press(Message::RetryMeaning)
                .padding([4, 12])
                .style(crate::style::outline),
        ]
        .spacing(8)
        .into(),
    };
    Some(panel)
}

/// Says which words of the query no note has (S34 R4).
fn absent_line(absent: &[String]) -> Option<String> {
    let quoted: Vec<String> = absent.iter().map(|w| format!("“{w}”")).collect();
    match quoted.as_slice() {
        [] => None,
        [one] => Some(format!("No note has the word {one}.")),
        many => Some(format!("No note has the words {}.", many.join(", "))),
    }
}

/// A thin progress bar at `done` of `total`.
pub(crate) fn bar<'a>(done: u64, total: u64) -> Element<'a, Message> {
    let total = total.max(1);
    let permille = u16::try_from(done.min(total) * 1000 / total).unwrap_or(1000);
    progress_bar(0.0..=1000.0, f32::from(permille))
        .girth(6)
        .length(Fill)
        .into()
}

/// A result by meaning: the heading, its file, and the line that says most
/// about the query (S35 R1c).
fn meaning_row<'a>(
    n: &'a Note,
    line: &str,
    current: bool,
    today: NaiveDate,
) -> Element<'a, Message> {
    let r = &n.record;
    let mut title = row![].spacing(6).align_y(iced::Center);
    if let Some(k) = &r.keyword {
        title = title.push(chip(
            k.clone(),
            if r.done { Chip::Done } else { Chip::Todo },
        ));
    }
    if let Some(p) = &r.priority {
        title = title.push(chip(format!("#{p}"), Chip::Priority));
    }
    // As in the heading list (S21 R6); the index doesn't know journal
    // entries, so they show as notes here.
    if r.keyword.is_none() && !r.is_intro() {
        title = title.push(chip("Note".into(), Chip::Note));
    }
    title = title.push(text(r.title.as_str()).size(14).width(Fill));
    // Tags and dates on their own line, as in the heading list (S24 R5).
    let mut chips = crate::app::note_chips(n, today);
    chips.push(text(r.path.as_str()).size(12).style(dim).into());
    let mut body = column![title, iced::widget::Row::from_vec(chips).spacing(6).wrap()].spacing(4);
    if let Some(line) = shortened(line) {
        body = body.push(text(line).size(12).style(dim));
    }
    button(body)
        .on_press(if r.is_intro() {
            Message::OpenIntro(r.path.clone())
        } else {
            Message::OpenHeading(r.path.clone(), r.heading)
        })
        .padding([3, 6])
        .width(Fill)
        .style(style::row(current))
        .into()
}

/// `line` cut to [`SNIPPET`] characters; `None` for an empty one.
fn shortened(line: &str) -> Option<String> {
    let line = line.trim();
    if line.is_empty() {
        None
    } else if line.chars().count() <= SNIPPET {
        Some(line.to_string())
    } else {
        Some(format!(
            "{}…",
            line.chars().take(SNIPPET).collect::<String>()
        ))
    }
}

fn results_view<'a>(
    r: &'a SearchResults,
    current: Option<(&'a str, Selected)>,
    today: NaiveDate,
    arrange: &Arrange<'_>,
    parts: &mut Vec<Element<'a, Message>>,
) {
    let shown = arrange.shown(r);
    let groups = group(shown.iter().copied().take(LIMIT));
    let files = group(shown.iter().copied()).len();
    parts.push(
        text(match shown.len() {
            0 if !r.notes.is_empty() => "Nothing matches the filter".into(),
            0 => "Nothing found".into(),
            n => format!(
                "{n} {} in {files} {}",
                if n == 1 { "result" } else { "results" },
                if files == 1 { "file" } else { "files" }
            ),
        })
        .size(13)
        .style(dim)
        .into(),
    );
    let query = Query::parse(&r.query);
    let terms: Vec<String> = query
        .text_terms()
        .iter()
        .map(|t| t.to_lowercase())
        .collect();
    for (path, notes) in groups {
        parts.push(text(path).size(12).font(bold()).style(dim).into());
        for n in notes {
            parts.push(note_row(n, &terms, is_current(n, current), today));
        }
    }
    if shown.len() > LIMIT {
        parts.push(
            text(format!(
                "and {} more; add words or filters to narrow it down",
                shown.len() - LIMIT
            ))
            .size(13)
            .style(dim)
            .into(),
        );
    }
}

/// Notes grouped by file, files in order of their best-ranked note, a
/// file's intro first in its group.
fn group<'n>(notes: impl IntoIterator<Item = &'n Note>) -> Vec<(&'n str, Vec<&'n Note>)> {
    let mut out: Vec<(&str, Vec<&Note>)> = Vec::new();
    for n in notes {
        let path = n.record.path.as_str();
        match out.iter_mut().find(|(p, _)| *p == path) {
            Some((_, v)) if n.record.is_intro() => v.insert(0, n),
            Some((_, v)) => v.push(n),
            None => out.push((path, vec![n])),
        }
    }
    out
}

fn note_row<'a>(
    n: &'a Note,
    terms: &[String],
    current: bool,
    today: NaiveDate,
) -> Element<'a, Message> {
    let r = &n.record;
    let mut title = row![].spacing(6).align_y(iced::Center);
    if r.is_intro() {
        title = title.push(text(crate::file::TOP_LABEL).size(12).style(dim));
    }
    if let Some(k) = &r.keyword {
        title = title.push(chip(
            k.clone(),
            if r.done { Chip::Done } else { Chip::Todo },
        ));
    }
    if let Some(p) = &r.priority {
        title = title.push(chip(format!("#{p}"), Chip::Priority));
    }
    // As in the heading list (S21 R6); the index doesn't know journal
    // entries, so they show as notes here.
    if r.keyword.is_none() && !r.is_intro() {
        title = title.push(chip("Note".into(), Chip::Note));
    }
    title = title.push(text(r.title.as_str()).size(14).width(Fill));
    // Tags and dates on their own line, as in the heading list (S24 R5).
    let chips = crate::app::note_chips(n, today);
    let mut body = column![title].spacing(4);
    if !chips.is_empty() {
        body = body.push(iced::widget::Row::from_vec(chips).spacing(6).wrap());
    }
    // A match in an imported file's text shows that line (S20 R7).
    let line = snippet(&r.text, terms).or_else(|| lines_snippet(&r.attachment_text, terms));
    if let Some(line) = line {
        body = body.push(text(line).size(12).style(dim));
    }
    button(body)
        .on_press(if r.is_intro() {
            Message::OpenIntro(r.path.clone())
        } else {
            Message::OpenHeading(r.path.clone(), r.heading)
        })
        .padding([3, 6])
        .width(Fill)
        .style(style::row(current))
        .into()
}

/// The order picker and filter chips, once there is a query (S21 R7).
fn controls<'a>(query: &str, arrange: &Arrange<'_>) -> Element<'a, Message> {
    if query.is_empty() {
        return space::horizontal().width(0).into();
    }
    row![
        pick_list(
            SearchSort::ALL,
            Some(SearchSort(arrange.sort)),
            |s: SearchSort| Message::SortSearch(s.0)
        )
        .text_size(12)
        .padding([2, 8]),
        headings::chips(arrange.filter),
    ]
    .spacing(8)
    .align_y(iced::Center)
    .padding(iced::Padding::default().left(14).right(14).bottom(6))
    .into()
}

/// How many earlier searches are offered.
const EARLIER: usize = 5;

/// The newest earlier searches.
fn recent(history: &[String]) -> Vec<&str> {
    history.iter().take(EARLIER).map(String::as_str).collect()
}

/// Earlier searches like `typed`: those starting with it first, then those
/// containing it, in any letter case; not `typed` itself (S24 R7).
fn matches<'h>(history: &'h [String], typed: &str) -> Vec<&'h str> {
    let typed = typed.trim().to_lowercase();
    let lower = |q: &String| q.to_lowercase();
    let starts = history
        .iter()
        .filter(|q| lower(q) != typed && lower(q).starts_with(&typed));
    let inside = history
        .iter()
        .filter(|q| !lower(q).starts_with(&typed) && lower(q).contains(&typed));
    starts
        .chain(inside)
        .take(EARLIER)
        .map(String::as_str)
        .collect()
}

/// A list of earlier searches; a click runs one.
fn earlier(lead: &'static str, list: Vec<&str>, parts: &mut Vec<Element<'_, Message>>) {
    if list.is_empty() {
        return;
    }
    parts.push(text(lead).size(12).font(bold()).style(dim).into());
    for q in list {
        parts.push(
            button(text(q.to_string()).size(13))
                .on_press(Message::RunSearch(q.to_string()))
                .padding([2, 6])
                .width(Fill)
                .style(style::row(false))
                .into(),
        );
    }
}

/// Width of a snippet, in characters.
const SNIPPET: usize = 110;

/// The first body line (`text` is the title, a newline, then the body)
/// containing one of `terms` (lowercase), cut to [`SNIPPET`] characters
/// around the match. `None` when only the title matched.
fn snippet(text: &str, terms: &[String]) -> Option<String> {
    lines_snippet(text.split_once('\n')?.1, terms)
}

/// The first line of `body` containing one of `terms`, cut as in
/// [`snippet`].
fn lines_snippet(body: &str, terms: &[String]) -> Option<String> {
    body.lines().find_map(|line| {
        let lower = line.to_lowercase();
        let at = terms.iter().filter_map(|t| lower.find(t.as_str())).min()?;
        let line = line.trim();
        let chars = line.chars().count();
        if chars <= SNIPPET {
            return Some(line.to_string());
        }
        // Byte offset in the lowercase line → characters, near enough.
        let pos = lower[..at].chars().count();
        let start = pos.saturating_sub(SNIPPET / 3).min(chars - SNIPPET);
        let cut: String = line.chars().skip(start).take(SNIPPET).collect();
        let pre = if start > 0 { "…" } else { "" };
        let post = if start + SNIPPET < chars { "…" } else { "" };
        Some(format!("{pre}{cut}{post}"))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn earlier_searches_like_the_typing_come_first() {
        // S24 R7.
        let h: Vec<String> = [
            "t.work budget",
            "garden",
            "Budget review",
            "i.todo t.work",
            "budget",
        ]
        .map(String::from)
        .to_vec();
        assert_eq!(
            matches(&h, "bud"),
            ["Budget review", "budget", "t.work budget"]
        );
        assert_eq!(matches(&h, "budget"), ["Budget review", "t.work budget"]);
        assert_eq!(matches(&h, "T.WORK"), ["t.work budget", "i.todo t.work"]);
        assert_eq!(matches(&h, "zzz"), Vec::<&str>::new());
        assert_eq!(recent(&h).len(), 5);
    }

    #[test]
    fn intros_lead_their_file_group() {
        let note = |path: &str, level: usize, title: &str| {
            Note::from(blossom_index::NoteRecord {
                path: path.into(),
                heading: 0,
                line: 1,
                level,
                title: title.into(),
                keyword: None,
                done: false,
                priority: None,
                tags: Vec::new(),
                inherited_tags: Vec::new(),
                scheduled: None,
                deadline: None,
                closed: None,
                created: None,
                events: Vec::new(),
                id: None,
                custom_id: None,
                modified: 0,
                progress: None,
                text: String::new(),
                attachment_text: String::new(),
                parents: Vec::new(),
                mail: String::new(),
            })
        };
        let notes = [
            note("a.org", 1, "A1"),
            note("b.org", 0, "B"),
            note("a.org", 0, "A"),
        ];
        let titles: Vec<(&str, Vec<&str>)> = group(&notes)
            .into_iter()
            .map(|(p, v)| (p, v.iter().map(|n| n.record.title.as_str()).collect()))
            .collect();
        assert_eq!(titles, [("a.org", vec!["A", "A1"]), ("b.org", vec!["B"])]);
    }

    #[test]
    fn snippets_show_the_matching_body_line() {
        let terms = vec!["milk".to_string()];
        assert_eq!(
            snippet("Shopping\nbread\n  Buy MILK today\n", &terms).as_deref(),
            Some("Buy MILK today")
        );
        // Title-only matches and term-less queries have none.
        assert_eq!(snippet("milk\nbread\n", &terms), None);
        assert_eq!(snippet("a\nmilk\n", &[]), None);
        // Long lines are cut around the match.
        let long = format!("t\n{}milk{}", "x".repeat(200), "y".repeat(200));
        let s = snippet(&long, &terms).unwrap();
        assert!(s.starts_with('…') && s.ends_with('…') && s.contains("milk"));
        assert_eq!(s.chars().count(), SNIPPET + 2);
        // An imported file's text has no title line (S20 R7).
        assert_eq!(
            lines_snippet("Invoice\nOctober hosting", &["hosting".to_string()]).as_deref(),
            Some("October hosting")
        );
    }
}
