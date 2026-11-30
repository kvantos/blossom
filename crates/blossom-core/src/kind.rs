//! What kind of item a heading is, for sorting, filtering and labels in a
//! heading list (S21): a task in progress, an open task, a done one, a
//! note, or a journal entry.

use crate::document::Document;
use crate::timestamp::Timestamp;

/// A heading's kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Kind {
    /// A not-done keyword counted as "in progress" (`IN-PROGRESS` by
    /// default).
    InProgress,
    /// Another not-done keyword (`TODO`).
    Todo,
    /// No keyword: a note.
    Note,
    /// No keyword, and a date log: under a date-tree day heading, or
    /// starting with a timestamp.
    Journal,
    /// A heading of a date tree itself (`2026`, `2026-11 November`,
    /// `2026-11-30 Monday`).
    Date,
    /// A done keyword.
    Done,
}

/// Heading `index`'s kind; `in_progress` names the keywords that mean
/// "in progress".
#[must_use]
pub fn kind(doc: &Document, index: usize, in_progress: &[String]) -> Kind {
    let Some(h) = doc.heading(index) else {
        return Kind::Note;
    };
    if let Some(k) = &h.keyword {
        return if doc.keywords().is_done(k) {
            Kind::Done
        } else if in_progress.iter().any(|p| p == k) {
            Kind::InProgress
        } else {
            Kind::Todo
        };
    }
    if date_heading(&h.title) {
        return Kind::Date;
    }
    let under_day = h
        .parent
        .and_then(|p| doc.heading(p))
        .is_some_and(|p| p.keyword.is_none() && day_heading(&p.title));
    if under_day || starts_with_timestamp(doc.body_text(index)) {
        Kind::Journal
    } else {
        Kind::Note
    }
}

/// `2026-11-30 Monday` (or just `2026-11-30`): a date tree's day.
fn day_heading(title: &str) -> bool {
    let t = title.trim();
    let date = t.get(..10).unwrap_or("");
    chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d").is_ok()
        && t[date.len()..]
            .chars()
            .all(|c| c.is_alphabetic() || c.is_whitespace())
}

/// A date tree's year (`2026`), month (`2026-11 November`) or day.
fn date_heading(title: &str) -> bool {
    let t = title.trim();
    let digits = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit());
    let rest_is_name = |s: &str| s.chars().all(|c| c.is_alphabetic() || c.is_whitespace());
    if t.len() == 4 && digits(t) {
        return true;
    }
    if let (Some(y), Some(m)) = (t.get(..4), t.get(5..7))
        && digits(y)
        && t.as_bytes().get(4) == Some(&b'-')
        && digits(m)
        && t.get(7..).is_some_and(rest_is_name)
    {
        return true;
    }
    day_heading(t)
}

/// The body's first non-blank line starts with a timestamp
/// (`[2026-11-30 Mon 10:15]`), as a capture with `%U` writes.
fn starts_with_timestamp(body: &str) -> bool {
    let Some(line) = body.lines().map(str::trim).find(|l| !l.is_empty()) else {
        return false;
    };
    Timestamp::scan(line)
        .first()
        .is_some_and(|(range, _)| range.start == 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Keywords;

    fn kinds(text: &str) -> Vec<Kind> {
        let doc = Document::parse(text.to_string(), Keywords::default());
        let p = vec!["IN-PROGRESS".to_string()];
        (0..doc.headings().len())
            .map(|i| kind(&doc, i, &p))
            .collect()
    }

    #[test]
    fn tasks_by_keyword() {
        assert_eq!(
            kinds("* TODO a\n* IN-PROGRESS b\n* DONE c\n* CANCELLED d\n"),
            [Kind::Todo, Kind::InProgress, Kind::Done, Kind::Done]
        );
    }

    #[test]
    fn notes_and_journal_entries() {
        // S21 R6 (user, 2026-11-30): under a date heading, or starting
        // with a timestamp; a task stays a task.
        let text = "* 2026\n** 2026-11 November\n*** 2026-11-30 Monday\n\
                    **** Call with Anna\n**** TODO Send the notes\n\
                    * Call with Bob\n[2026-11-30 Mon 10:15]\nSaid yes.\n\
                    * Shopping list\n- milk\n\
                    * Meeting\nOn [2026-11-30 Mon] we met.\n";
        assert_eq!(
            kinds(text),
            [
                Kind::Date,
                Kind::Date,
                Kind::Date,
                Kind::Journal,
                Kind::Todo,
                Kind::Journal,
                Kind::Note,
                Kind::Note,
            ]
        );
    }

    #[test]
    fn date_headings() {
        assert!(date_heading("2026"));
        assert!(date_heading("2026-11 November"));
        assert!(date_heading("2026-11-30 Monday"));
        assert!(date_heading("2026-11-30"));
        assert!(!date_heading("2026 plans"));
        assert!(!date_heading("Meeting 2026-11-30"));
        assert!(!date_heading("1234567"));
    }
}
