//! Sorting and filtering a file's heading list (S21). File order is the
//! outline tree; any other order, or any filter, gives a flat list.

use std::collections::BTreeSet;

use blossom_core::kind::{Kind, kind};
use blossom_core::{Document, Timestamp};
use serde::{Deserialize, Serialize};

/// How the heading list is ordered (S21 R1).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Sort {
    /// As in the file, as a tree (the default).
    #[default]
    File,
    /// Earliest DEADLINE first.
    Deadline,
    /// Earliest SCHEDULED first.
    Scheduled,
    /// In progress, open, notes, done.
    Status,
    /// Last edited first (S28 R5).
    Edited,
}

impl Sort {
    /// Every order, for the picker.
    pub const ALL: [Sort; 5] = [
        Sort::File,
        Sort::Edited,
        Sort::Deadline,
        Sort::Scheduled,
        Sort::Status,
    ];
}

impl std::fmt::Display for Sort {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Sort::File => "File order",
            Sort::Deadline => "By deadline",
            Sort::Scheduled => "By scheduled date",
            Sort::Status => "By status",
            Sort::Edited => "Recently edited",
        })
    }
}

/// A filter chip (S21 R4). None chosen shows everything.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Show {
    /// In-progress tasks.
    InProgress,
    /// Other open tasks.
    Todo,
    /// Done tasks.
    Done,
    /// Notes and journal entries.
    Notes,
}

impl Show {
    /// The chips, in order.
    pub const ALL: [Show; 4] = [Show::InProgress, Show::Todo, Show::Done, Show::Notes];

    /// The chip's text.
    pub fn label(self) -> &'static str {
        match self {
            Show::InProgress => "In progress",
            Show::Todo => "TODO",
            Show::Done => "Done",
            Show::Notes => "Notes",
        }
    }

    fn takes(self, k: Kind) -> bool {
        match self {
            Show::InProgress => k == Kind::InProgress,
            Show::Todo => k == Kind::Todo,
            Show::Done => k == Kind::Done,
            Show::Notes => matches!(k, Kind::Note | Kind::Journal),
        }
    }
}

/// The filter chips (shared by the heading list and the search results)
/// and the search results' order, for as long as the app runs.
#[derive(Clone, Debug, Default)]
pub struct Arranging {
    /// The chips that are on; none shows all (S21 R4).
    pub filter: BTreeSet<Show>,
    /// The search results' order; `File` is best match (S21 R7).
    pub search_sort: Sort,
}

/// Whether the list is flat: sorted, or filtered (S21 R5).
pub fn flat(sort: Sort, filter: &BTreeSet<Show>) -> bool {
    sort != Sort::File || !filter.is_empty()
}

/// The headings to show, flat, in order (S21 R1–R4). `edited` is when each
/// heading was last edited, for that order (S28 R5).
pub fn list(
    doc: &Document,
    sort: Sort,
    filter: &BTreeSet<Show>,
    in_progress: &[String],
    edited: &[Option<i64>],
) -> Vec<usize> {
    let kinds: Vec<Kind> = (0..doc.headings().len())
        .map(|i| kind(doc, i, in_progress))
        .collect();
    let mut out: Vec<usize> = (0..kinds.len())
        .filter(|&i| filter.is_empty() || filter.iter().any(|s| s.takes(kinds[i])))
        .collect();
    let date = |i: usize, deadline: bool| -> Option<Timestamp> {
        let h = doc.heading(i)?;
        if deadline {
            h.planning.deadline.clone()
        } else {
            h.planning.scheduled.clone()
        }
    };
    // Dated first, earliest first; undated after; ties keep file order
    // (the sort is stable).
    let by = |deadline: bool| {
        move |i: &usize| date(*i, deadline).map_or((1, None), |t| (0, Some((t.date, t.time))))
    };
    match sort {
        Sort::File => {}
        // Latest first; ones without a time after, in file order.
        Sort::Edited => out.sort_by_key(|&i| {
            let time = edited.get(i).copied().flatten();
            (time.is_none(), std::cmp::Reverse(time))
        }),
        Sort::Deadline => out.sort_by_key(by(true)),
        Sort::Scheduled => out.sort_by_key(by(false)),
        Sort::Status => out.sort_by_key(|&i| {
            let rank = match kinds[i] {
                Kind::InProgress => 0,
                Kind::Todo => 1,
                Kind::Note | Kind::Journal | Kind::Date => 2,
                Kind::Done => 3,
            };
            // Open tasks by when they're scheduled, then due.
            let when = if rank < 2 {
                (by(false)(&i), by(true)(&i))
            } else {
                ((1, None), (1, None))
            };
            (rank, when)
        }),
    }
    out
}

/// A search result's kind, from what the index keeps: its keyword (a
/// result without one counts as a note; journal entries are notes there).
pub fn note_kind(n: &blossom_index::Note, in_progress: &[String]) -> Kind {
    match &n.record.keyword {
        None => Kind::Note,
        Some(_) if n.record.done => Kind::Done,
        Some(k) if in_progress.iter().any(|p| p == k) => Kind::InProgress,
        Some(_) => Kind::Todo,
    }
}

/// Search results filtered and ordered like a heading list (S21 R7);
/// `Sort::File` keeps the search's own order (best match first).
pub fn arrange<'n>(
    notes: &'n [blossom_index::Note],
    sort: Sort,
    filter: &BTreeSet<Show>,
    in_progress: &[String],
) -> Vec<&'n blossom_index::Note> {
    let mut out: Vec<&blossom_index::Note> = notes
        .iter()
        .filter(|n| filter.is_empty() || filter.iter().any(|s| s.takes(note_kind(n, in_progress))))
        .collect();
    let when = |t: Option<&Timestamp>| t.map_or((1, None), |t| (0, Some((t.date, t.time))));
    match sort {
        // The search has no edit times and doesn't offer that order.
        Sort::File | Sort::Edited => {}
        Sort::Deadline => out.sort_by_key(|n| when(n.deadline.as_ref())),
        Sort::Scheduled => out.sort_by_key(|n| when(n.scheduled.as_ref())),
        Sort::Status => out.sort_by_key(|n| {
            let rank = match note_kind(n, in_progress) {
                Kind::InProgress => 0,
                Kind::Todo => 1,
                Kind::Note | Kind::Journal | Kind::Date => 2,
                Kind::Done => 3,
            };
            (rank, when(n.scheduled.as_ref()), when(n.deadline.as_ref()))
        }),
    }
    out
}

/// The search pane's order picker: the same orders, the first one named
/// for what it is there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SearchSort(pub Sort);

impl SearchSort {
    /// Every order, for the picker.
    pub const ALL: [SearchSort; 4] = [
        SearchSort(Sort::File),
        SearchSort(Sort::Deadline),
        SearchSort(Sort::Scheduled),
        SearchSort(Sort::Status),
    ];
}

impl std::fmt::Display for SearchSort {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.0 {
            Sort::File => f.write_str("Best match"),
            other => other.fmt(f),
        }
    }
}

/// The filter chips, `All` first (S21 R4); shared by the heading list
/// and the search results.
pub fn chips<'a>(filter: &BTreeSet<Show>) -> iced::Element<'a, crate::app::Message> {
    use crate::app::Message;
    use iced::widget::{button, row, text};
    let chip = |label: &'static str, on: bool, msg: Message| {
        button(text(label).size(12))
            .on_press(msg)
            .padding([2, 8])
            .style(if on { button::primary } else { button::text })
    };
    let mut chips = row![chip(
        "All",
        filter.is_empty(),
        Message::FilterHeadings(None)
    )]
    .spacing(2);
    for s in Show::ALL {
        chips = chips.push(chip(
            s.label(),
            filter.contains(&s),
            Message::FilterHeadings(Some(s)),
        ));
    }
    chips.wrap().into()
}

/// The titles of heading `index`'s ancestors, `Garden › Raised bed`, for a
/// flat list's breadcrumb; empty at the top level.
pub fn path(doc: &Document, index: usize) -> String {
    let mut titles = Vec::new();
    let mut at = doc.heading(index).and_then(|h| h.parent);
    while let Some(p) = at.and_then(|p| doc.heading(p)) {
        titles.push(p.title.clone());
        at = p.parent;
    }
    titles.reverse();
    titles.join(" › ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use blossom_core::Keywords;

    const TEXT: &str = "* Garden\n\
        ** TODO Dig\nSCHEDULED: <2026-12-03 Thu>\n\
        ** DONE Buy seeds\nDEADLINE: <2026-11-01 Sun>\n\
        ** IN-PROGRESS Build bed\nDEADLINE: <2026-12-20 Sun>\n\
        ** TODO Water\nDEADLINE: <2026-11-28 Sat> SCHEDULED: <2026-11-27 Fri>\n\
        * Ideas\n\
        * IN-PROGRESS Paint\n";

    fn titles(doc: &Document, list: &[usize]) -> Vec<String> {
        list.iter()
            .map(|&i| doc.heading(i).unwrap().title.clone())
            .collect()
    }

    fn run(sort: Sort, filter: &[Show]) -> Vec<String> {
        let doc = Document::parse(TEXT.to_string(), Keywords::default());
        let filter: BTreeSet<Show> = filter.iter().copied().collect();
        titles(
            &doc,
            &list(
                &doc,
                sort,
                &filter,
                &["IN-PROGRESS".to_string()],
                &[None, Some(5), None, Some(9), Some(5)],
            ),
        )
    }

    #[test]
    fn by_status_in_progress_first_done_last() {
        // S21 R2: in progress, open tasks by scheduled then due, notes,
        // done.
        assert_eq!(
            run(Sort::Status, &[]),
            [
                "Build bed",
                "Paint",
                "Water",
                "Dig",
                "Garden",
                "Ideas",
                "Buy seeds"
            ]
        );
    }

    #[test]
    fn by_dates_earliest_first_undated_after() {
        // S21 R3.
        assert_eq!(
            run(Sort::Deadline, &[]),
            [
                "Buy seeds",
                "Water",
                "Build bed",
                "Garden",
                "Dig",
                "Ideas",
                "Paint"
            ]
        );
        assert_eq!(
            run(Sort::Scheduled, &[]),
            [
                "Water",
                "Dig",
                "Garden",
                "Buy seeds",
                "Build bed",
                "Ideas",
                "Paint"
            ]
        );
    }

    #[test]
    fn recently_edited_first_the_rest_in_file_order() {
        // S28 R5, R6.
        assert_eq!(
            run(Sort::Edited, &[]),
            [
                "Build bed",
                "Dig",
                "Water",
                "Garden",
                "Buy seeds",
                "Ideas",
                "Paint"
            ]
        );
    }

    #[test]
    fn filters_combine() {
        // S21 R4: chips add up; none shows all.
        assert_eq!(run(Sort::File, &[Show::InProgress]), ["Build bed", "Paint"]);
        assert_eq!(
            run(Sort::File, &[Show::Done, Show::Notes]),
            ["Garden", "Buy seeds", "Ideas"]
        );
        assert_eq!(run(Sort::File, &[]).len(), 7);
        assert!(!flat(Sort::File, &BTreeSet::new()));
        assert!(flat(Sort::File, &[Show::Todo].into_iter().collect()));
        assert!(flat(Sort::Status, &BTreeSet::new()));
    }

    #[test]
    fn search_results_filter_and_sort_too() {
        // S21 R7.
        let doc = Document::parse(TEXT.to_string(), Keywords::default());
        let notes: Vec<blossom_index::Note> =
            blossom_index::records("g.org", &doc, &Keywords::default(), 0)
                .into_iter()
                .map(blossom_index::Note::from)
                .collect();
        let p = ["IN-PROGRESS".to_string()];
        let titles = |v: Vec<&blossom_index::Note>| -> Vec<String> {
            v.iter().map(|n| n.record.title.clone()).collect()
        };
        let only: BTreeSet<Show> = [Show::InProgress].into_iter().collect();
        assert_eq!(
            titles(arrange(&notes, Sort::File, &only, &p)),
            ["Build bed", "Paint"]
        );
        let all = arrange(&notes, Sort::Status, &BTreeSet::new(), &p);
        assert_eq!(all.last().unwrap().record.title, "Buy seeds");
        assert_eq!(SearchSort(Sort::File).to_string(), "Best match");
    }

    #[test]
    fn breadcrumbs() {
        let doc = Document::parse(TEXT.to_string(), Keywords::default());
        assert_eq!(path(&doc, 0), "");
        assert_eq!(path(&doc, 1), "Garden");
    }
}
