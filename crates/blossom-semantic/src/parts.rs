//! Cutting notes into the parts search by meaning reads (S35 R1).
//!
//! A model makes one vector from at most some hundred words, and one
//! vector can't hold a long email's every detail anyway. So a note is cut
//! into parts, each with a line on top saying where it is. The same note
//! always gives the same parts, so only their vectors are stored.

use std::fmt::Write as _;
use std::ops::Range;

use blossom_index::Note;

use crate::text_hash;

/// A part's text is about this many tokens (some 150 English words), as
/// [`tokens`] guesses them.
const TARGET: f32 = 220.0;

/// The last piece of a part is repeated in the next when it is at most
/// this long, so what spans the cut is found.
const OVERLAP: f32 = 40.0;

/// Longest line on top of a part, in characters.
const TOP: usize = 300;

/// Longest email people line in it.
const MAIL: usize = 160;

/// Longest address of a link kept as text.
const ADDRESS: usize = 60;

/// The parts of a list of notes.
#[derive(Clone, Debug, Default)]
pub struct Parts {
    /// Every part's hash and text, note by note.
    all: Vec<(u64, String)>,
    /// Each note's range in `all`; never empty.
    notes: Vec<Range<usize>>,
}

impl Parts {
    /// The parts of `notes`.
    #[must_use]
    pub fn of(notes: &[Note]) -> Parts {
        let mut out = Parts::default();
        for n in notes {
            let start = out.all.len();
            let top = top(n);
            for body in bodies(n) {
                let text = if body.is_empty() {
                    top.clone()
                } else {
                    format!("{top}\n{body}")
                };
                out.all.push((text_hash(&text), text));
            }
            out.notes.push(start..out.all.len());
        }
        out
    }

    /// Every part, note by note: its store key and its text.
    #[must_use]
    pub fn all(&self) -> &[(u64, String)] {
        &self.all
    }

    /// The parts of the note at `index`.
    #[must_use]
    pub fn note(&self, index: usize) -> &[(u64, String)] {
        self.notes
            .get(index)
            .and_then(|r| self.all.get(r.clone()))
            .unwrap_or_default()
    }

    /// How many notes.
    #[must_use]
    pub fn notes(&self) -> usize {
        self.notes.len()
    }
}

/// What a note is and where: `title - parent - its parent - file`, then an
/// email's people. The title first: measured, that finds more than the
/// path in its order (S35).
fn top(n: &Note) -> String {
    let r = &n.record;
    let file = r.path.strip_suffix(".org").unwrap_or(&r.path);
    let mut line = plain(&r.title);
    for t in r.parents.iter().rev() {
        let _ = write!(line, " - {}", plain(t));
    }
    if file != r.title {
        let _ = write!(line, " - {file}");
    }
    let mut line = cut(&line, TOP);
    if !r.mail.is_empty() {
        let _ = write!(line, "\n{}", cut(&r.mail, MAIL));
    }
    line
}

/// Everything a note says, for looking up words: where it is, its text and
/// that of a file it imported.
pub(crate) fn whole(n: &Note) -> String {
    let r = &n.record;
    format!(
        "{} {} {}\n{}\n{}",
        r.path.strip_suffix(".org").unwrap_or(&r.path),
        r.parents.join(" "),
        r.mail,
        r.text,
        r.attachment_text
    )
}

/// The texts of a note's parts, without the line on top; one empty text
/// for a note that is only its title.
pub(crate) fn bodies(n: &Note) -> Vec<String> {
    let r = &n.record;
    // `text` is the title, a newline, then the body.
    let own = r.text.split_once('\n').map_or("", |(_, b)| b);
    let mut out = cut_up(own);
    out.extend(cut_up(&r.attachment_text));
    if out.is_empty() {
        out.push(String::new());
    }
    out
}

/// About how many tokens a model makes of `text`, whichever model: a
/// little high, so that parts aren't too long.
pub(crate) fn tokens(text: &str) -> f32 {
    text.chars()
        .map(|c| match c {
            ' ' => 0.02,
            c if c.is_ascii_alphanumeric() => 0.28,
            c if c.is_ascii() => 0.6,
            // Chinese, Japanese and Korean.
            '\u{2e80}'..='\u{9fff}' | '\u{ac00}'..='\u{d7af}' => 1.0,
            c if c.is_alphanumeric() => 0.42,
            _ => 0.8,
        })
        .sum()
}

/// `text` in parts of about [`TARGET`] tokens.
fn cut_up(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    // The part being filled: its pieces, and their size.
    let mut part: Vec<Piece> = Vec::new();
    let mut size = 0.0;
    let close = |part: &mut Vec<Piece>, out: &mut Vec<String>| {
        let mut s = String::new();
        for (i, p) in part.iter().enumerate() {
            if i > 0 && p.starts_line {
                s.truncate(s.trim_end().len());
                s.push('\n');
            }
            s.push_str(&p.text);
        }
        let s = s.trim();
        if !s.is_empty() {
            out.push(s.to_string());
        }
        part.clear();
    };
    for line in text.lines() {
        let line = plain(line);
        let line = line.trim();
        if line.is_empty() {
            // A good place to cut, once there is enough.
            if size > TARGET * 0.6 {
                close(&mut part, &mut out);
                size = 0.0;
            }
            continue;
        }
        // The line under a summary (S36 R8) says nothing.
        if line.len() >= 5 && line.bytes().all(|b| b == b'-') {
            continue;
        }
        if line.starts_with("#+begin_") || line.starts_with("#+end_") {
            continue;
        }
        for (i, text) in pieces(line).into_iter().enumerate() {
            let t = tokens(&text);
            if size + t > TARGET && !part.is_empty() {
                let last = part.last().filter(|p| p.size <= OVERLAP).cloned();
                // Not when it is all there is: it would only be repeated.
                let last = last.filter(|_| part.len() > 1);
                close(&mut part, &mut out);
                size = last.as_ref().map_or(0.0, |p| p.size);
                part.extend(last);
            }
            size += t;
            part.push(Piece {
                text,
                size: t,
                starts_line: i == 0,
            });
        }
    }
    close(&mut part, &mut out);
    out
}

/// A line, or a piece of a long one.
#[derive(Clone)]
struct Piece {
    text: String,
    size: f32,
    starts_line: bool,
}

/// A line whole, or in sentences when it is long, and a long sentence in
/// runs of words; together they are the line, spaces included.
fn pieces(line: &str) -> Vec<String> {
    const LONG: f32 = TARGET / 2.0;
    if tokens(line) <= LONG {
        return vec![line.to_string()];
    }
    let mut out = Vec::new();
    for sentence in sentences(line) {
        let mut run = String::new();
        let mut size = 0.0;
        for word in sentence.split_inclusive(' ') {
            // A "word" can be a line of Chinese, or of base64.
            for bit in bits(word, LONG) {
                let t = tokens(bit);
                if size + t > LONG && !run.is_empty() {
                    out.push(std::mem::take(&mut run));
                    size = 0.0;
                }
                run.push_str(bit);
                size += t;
            }
        }
        if !run.is_empty() {
            out.push(run);
        }
    }
    out
}

/// `line` cut after its full stops.
fn sentences(line: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut chars = line.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        let end = i + c.len_utf8();
        let next_is_space = chars.peek().is_none_or(|(_, n)| *n == ' ');
        if matches!(c, '。' | '！' | '？') || (matches!(c, '.' | '!' | '?') && next_is_space) {
            out.push(&line[start..end]);
            start = end;
        }
    }
    if start < line.len() {
        out.push(&line[start..]);
    }
    out
}

/// `word` in bits of at most `most` tokens.
fn bits(word: &str, most: f32) -> Vec<&str> {
    let mut out = Vec::new();
    let (mut start, mut size) = (0, 0.0);
    for (i, c) in word.char_indices() {
        let t = tokens(c.encode_utf8(&mut [0; 4]));
        if size + t > most {
            out.push(&word[start..i]);
            (start, size) = (i, 0.0);
        }
        size += t;
    }
    out.push(&word[start..]);
    out
}

/// `line` with links as their labels, and long addresses cut: an email's
/// can be hundreds of letters that say nothing.
fn plain(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(i) = rest.find("[[") {
        let Some(end) = rest[i..].find("]]").map(|e| i + e) else {
            break;
        };
        out.push_str(&rest[..i]);
        let inside = &rest[i + 2..end];
        match inside.split_once("][") {
            Some((_, label)) => out.push_str(label),
            None => out.push_str(inside),
        }
        rest = &rest[end + 2..];
    }
    out.push_str(rest);
    if !out.contains("://") {
        return out;
    }
    out.split(' ')
        .map(|w| {
            if w.contains("://") {
                cut(w, ADDRESS)
            } else {
                w.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// At most `most` characters of `s`.
fn cut(s: &str, most: usize) -> String {
    s.chars().take(most).collect()
}

#[cfg(test)]
mod tests {
    use blossom_core::{Document, Keywords};
    use blossom_index::records;

    use super::*;

    fn notes(org: &str) -> Vec<Note> {
        let doc = Document::parse(org, Keywords::default());
        records("work/data.org", &doc, &Keywords::default(), 0)
            .into_iter()
            .map(Note::from)
            .collect()
    }

    #[test]
    fn every_word_is_in_a_part_and_no_part_is_long() {
        // S35 R1: English lines, one endless line, Russian and Chinese.
        let english = (0..400)
            .map(|i| format!("word{i} is here."))
            .collect::<Vec<_>>()
            .join(" ");
        let lines = (0..300)
            .map(|i| format!("line{i} says something"))
            .collect::<Vec<_>>()
            .join("\n");
        let russian = (0..300)
            .map(|i| format!("строка{i} о договоре"))
            .collect::<Vec<_>>()
            .join("\n\n");
        let chinese = "会议纪要".repeat(300);
        for text in [&english, &lines, &russian, &chinese] {
            let parts = cut_up(text);
            assert!(parts.len() > 3, "{}", parts.len());
            for p in &parts {
                assert!(tokens(p) <= TARGET * 1.3, "{}", tokens(p));
            }
            let all = parts.join(" ");
            for w in text.split_whitespace().filter(|w| w.len() < 60) {
                assert!(all.contains(w), "{w}");
            }
        }
        assert_eq!(cut_up(&chinese).concat(), chinese);
        assert_eq!(cut_up(" \n\n"), [""; 0]);
    }

    #[test]
    fn a_change_touches_few_parts() {
        let text = |x: &str| {
            let paragraphs: Vec<String> = (0..60)
                .map(|i| {
                    let word = if i == 30 { x } else { "same" };
                    format!("Paragraph {i} is about the {word} thing and goes on for a while.\n")
                })
                .collect();
            format!("* Long\n{}", paragraphs.join("\n"))
        };
        let (a, b) = (
            Parts::of(&notes(&text("old"))),
            Parts::of(&notes(&text("new"))),
        );
        assert!(a.all().len() > 4);
        let new = b.all().iter().filter(|p| !a.all().contains(p)).count();
        assert!((1..=2).contains(&new), "{new}");
    }

    #[test]
    fn parts_say_where_they_are() {
        // S35 R1a.
        let n = notes(
            "* Crosswalk\n** Load the file\nBy [[https://x.org/?u=1234][Friday]].\n* Mail\n\
             :PROPERTIES:\n:FROM: Anna <a@x.org>\n:TO: Sergey\n:SHA256: 1\n:END:\nHello\n",
        );
        let p = Parts::of(&n);
        assert_eq!(p.notes(), 3);
        assert_eq!(p.note(0)[0].1, "Crosswalk - work/data");
        assert_eq!(
            p.note(1)[0].1,
            "Load the file - Crosswalk - work/data\nBy Friday."
        );
        assert_eq!(
            p.note(2)[0].1,
            "Mail - work/data\nFrom: Anna <a@x.org>, To: Sergey\nHello"
        );
        assert_eq!(p.note(9), []);
        assert!(whole(&n[1]).contains("Crosswalk"));
        let long = plain(&format!("see https://t.co/{} now", "x".repeat(500)));
        assert_eq!(long.chars().count(), "see  now".len() + ADDRESS);
    }
}
