//! Dates in plain text, such as the text read from a photo of a poster
//! (S31 R3): `2026-12-30`, `30.12.2026`, `30/12/26`, `30 December 2026`,
//! `Dec 30`, `2026年12月30日`, each with the time after it, if any.

#![allow(clippy::many_single_char_names)] // y, m, d

use chrono::{Datelike, NaiveDate, NaiveTime};

/// A date found in text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    /// The date.
    pub date: NaiveDate,
    /// The time right after it.
    pub time: Option<NaiveTime>,
}

/// A piece of the text.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Token<'a> {
    /// A number, with how many digits it has.
    Number(u32, usize),
    /// Letters.
    Word(&'a str),
    /// Any other character that isn't a space.
    Sign(char),
}

fn tokens(text: &str) -> Vec<Token<'_>> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        let run = |keep: fn(char) -> bool| rest.find(|c| !keep(c)).unwrap_or(rest.len());
        let len = if c.is_ascii_digit() {
            let len = run(|c| c.is_ascii_digit());
            // A longer number is no part of a date, whatever it holds.
            out.push(match rest[..len].parse() {
                Ok(n) if len <= 4 => Token::Number(n, len),
                _ => Token::Sign('#'),
            });
            len
        } else if c.is_ascii_alphabetic() {
            let len = run(|c| c.is_ascii_alphabetic());
            out.push(Token::Word(&rest[..len]));
            len
        } else {
            if !c.is_whitespace() {
                out.push(Token::Sign(c));
            }
            c.len_utf8()
        };
        rest = &rest[len..];
    }
    out
}

/// The month a word names: in full, or its first three letters or more.
fn month(word: &str) -> Option<u32> {
    const NAMES: [&str; 12] = [
        "january",
        "february",
        "march",
        "april",
        "may",
        "june",
        "july",
        "august",
        "september",
        "october",
        "november",
        "december",
    ];
    let word = word.to_ascii_lowercase();
    let n = NAMES
        .iter()
        .position(|n| word.len() >= 3 && n.starts_with(&word))?;
    u32::try_from(n + 1).ok()
}

/// `y`, written with `digits` digits, as a year.
fn year(y: u32, digits: usize) -> Option<i32> {
    match digits {
        4 if (1900..2200).contains(&y) => i32::try_from(y).ok(),
        2 => i32::try_from(2000 + y).ok(),
        _ => None,
    }
}

/// A date without a year: the next one from `today`.
fn coming(month: u32, day: u32, today: NaiveDate) -> Option<NaiveDate> {
    let this = NaiveDate::from_ymd_opt(today.year(), month, day);
    this.filter(|d| *d >= today)
        .or_else(|| NaiveDate::from_ymd_opt(today.year() + 1, month, day))
}

/// The date `t` starts with (two when day and month could be either way
/// round) and how many tokens it takes.
fn date_at(t: &[Token<'_>], today: NaiveDate) -> Option<(Vec<NaiveDate>, usize)> {
    use Token::{Number, Sign, Word};
    let ymd = |y: Option<i32>, m, d| NaiveDate::from_ymd_opt(y?, m, d);
    let one = |d: Option<NaiveDate>, n| d.map(|d| (vec![d], n));
    match t {
        [
            Number(y, 4),
            Sign('年'),
            Number(m, _),
            Sign('月'),
            Number(d, _),
            Sign('日' | '号'),
            ..,
        ] => one(ymd(year(*y, 4), *m, *d), 6),
        [
            Number(m, _),
            Sign('月'),
            Number(d, _),
            Sign('日' | '号'),
            ..,
        ] => one(coming(*m, *d, today), 4),
        [
            Number(y, 4),
            Sign(a @ ('-' | '/' | '.')),
            Number(m, _),
            Sign(b),
            Number(d, _),
            ..,
        ] if a == b => one(ymd(year(*y, 4), *m, *d), 5),
        [
            Number(d, 1 | 2),
            Sign(a @ ('-' | '/' | '.')),
            Number(m, 1 | 2),
            Sign(b),
            Number(y, n),
            ..,
        ] if a == b => {
            let y = year(*y, *n);
            let mut dates: Vec<NaiveDate> = ymd(y, *m, *d).into_iter().collect();
            // Only slashes are also written month first.
            if *a == '/' && (d != m || dates.is_empty()) {
                dates.extend(ymd(y, *d, *m));
            }
            (!dates.is_empty()).then_some((dates, 5))
        }
        // 30 December 2026, 30th of Dec, 2026
        [Number(d, 1 | 2), rest @ ..] => {
            let skip = rest
                .iter()
                .take(2)
                .take_while(|t| matches!(t, Word("st" | "nd" | "rd" | "th" | "of") | Sign('.')))
                .count();
            let Some(Word(name)) = rest.get(skip) else {
                return None;
            };
            let m = month(name)?;
            let (y, n) = year_after(&rest[skip + 1..]);
            let date = y.map_or_else(|| coming(m, *d, today), |y| ymd(Some(y), m, *d));
            one(date, skip + 2 + n)
        }
        // December 30, 2026
        [Word(name), rest @ ..] => {
            let m = month(name)?;
            let dot = usize::from(rest.first() == Some(&Sign('.')));
            let Some(Number(d, 1 | 2)) = rest.get(dot) else {
                return None;
            };
            let mut at = dot + 1;
            if let Some(Word("st" | "nd" | "rd" | "th")) = rest.get(at) {
                at += 1;
            }
            let (y, n) = year_after(&rest[at..]);
            let date = y.map_or_else(|| coming(m, *d, today), |y| ymd(Some(y), m, *d));
            one(date, 1 + at + n)
        }
        _ => None,
    }
}

/// A four-digit year at the start of `t`, maybe after a comma, and the
/// tokens it takes.
fn year_after(t: &[Token<'_>]) -> (Option<i32>, usize) {
    let comma = usize::from(matches!(t.first(), Some(Token::Sign(',' | '.'))));
    match t.get(comma) {
        Some(Token::Number(y, 4)) => (year(*y, 4), comma + 1),
        _ => (None, 0),
    }
}

/// The time right after a date: `10:00`, `, 10:00`, `at 7 pm`, `(19:30)`.
fn time_after(t: &[Token<'_>]) -> Option<NaiveTime> {
    use Token::{Number, Sign, Word};
    let skip = t
        .iter()
        .take(2)
        .take_while(|t| {
            matches!(
                t,
                Sign(',' | '(' | '-' | '–' | '|' | '·') | Word("at" | "from")
            )
        })
        .count();
    let half = |w: Option<&Token<'_>>| match w {
        Some(Word(w)) if w.eq_ignore_ascii_case("pm") => Some(true),
        Some(Word(w)) if w.eq_ignore_ascii_case("am") => Some(false),
        _ => None,
    };
    let hour = |h: u32, pm: Option<bool>| match pm {
        Some(_) if !(1..=12).contains(&h) => None,
        Some(pm) => Some(h % 12 + if pm { 12 } else { 0 }),
        None => Some(h),
    };
    match &t[skip..] {
        [Number(h, 1 | 2), Sign(':'), Number(m, 2), rest @ ..] => {
            NaiveTime::from_hms_opt(hour(*h, half(rest.first()))?, *m, 0)
        }
        [Number(h, 1 | 2), rest @ ..] => {
            NaiveTime::from_hms_opt(hour(*h, Some(half(rest.first())?))?, 0, 0)
        }
        _ => None,
    }
}

/// The dates in `text`, in order, each once. A date without a year is the
/// next one from `today`; `3/4/2026` gives both the 3rd of April and the
/// 4th of March.
#[must_use]
pub fn find(text: &str, today: NaiveDate) -> Vec<Found> {
    let all = tokens(text);
    let mut out: Vec<Found> = Vec::new();
    let mut at = 0;
    while at < all.len() {
        // Inside a longer run (1.2.3.2026, 5-12-2026-7) nothing is a date.
        let Some((dates, n)) = date_at(&all[at..], today) else {
            at += 1;
            continue;
        };
        at += n;
        let time = time_after(&all[at..]);
        for date in dates {
            let found = Found { date, time };
            if !out.contains(&found) {
                out.push(found);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(text: &str) -> Vec<String> {
        let today = NaiveDate::from_ymd_opt(2026, 12, 29).unwrap();
        find(text, today)
            .iter()
            .map(|f| match f.time {
                Some(t) => format!("{} {}", f.date, t.format("%H:%M")),
                None => f.date.to_string(),
            })
            .collect()
    }

    #[test]
    fn dates_in_the_usual_forms() {
        // S31 R3.
        for text in [
            "Due 2027-01-05.",
            "am 05.01.2027",
            "5.1.27",
            "January 5th, 2027",
            "Jan. 5 2027",
            "5 JAN 2027",
            "the 5th of January",
            "2027年1月5日",
            "1月5日",
        ] {
            assert_eq!(found(text), ["2027-01-05"], "{text}");
        }
        // Day or month first: both are offered.
        assert_eq!(found("5/1/2027"), ["2027-01-05", "2027-05-01"]);
        assert_eq!(found("12/30/2026"), ["2026-12-30"]);
        assert_eq!(found("30/12/2026"), ["2026-12-30"]);
        // Without a year: the next one.
        assert_eq!(found("Dec 29"), ["2026-12-29"]);
        assert_eq!(found("28 December"), ["2027-12-28"]);
    }

    #[test]
    fn the_time_after_a_date_goes_along() {
        assert_eq!(found("5 Jan 2027, 19:30 Main Hall"), ["2027-01-05 19:30"]);
        assert_eq!(found("Jan 5 at 7 pm"), ["2027-01-05 19:00"]);
        assert_eq!(found("Jan 5, 12:15 AM"), ["2027-01-05 00:15"]);
        assert_eq!(found("2027-01-05 (10:00-12:00)"), ["2027-01-05 10:00"]);
        assert_eq!(found("5 Jan 2027 12 seats"), ["2027-01-05"]);
    }

    #[test]
    fn other_numbers_are_not_dates() {
        for text in [
            "",
            "Room 12, tel. 030 123456",
            "2026",
            "31.02.2027",
            "version 1.2.3",
            "may I have 3 of them",
            "Total 12.50",
            "13/13/2027",
            "学习 20 个",
        ] {
            assert_eq!(found(text), [""; 0], "{text}");
        }
        // Each date once.
        assert_eq!(
            found("5 Jan 2027 and 2027-01-05, then 2027-01-06"),
            ["2027-01-05", "2027-01-06"]
        );
    }
}
