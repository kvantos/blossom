//! A heading for people who don't use Org (S32): its sections, and the
//! sections as Markdown.

use std::fmt::Write as _;

use chrono::NaiveDate;

use crate::render::{self, Block, Span};
use crate::share::text_of;
use crate::{Document, Heading, TimeUnit, Timestamp};

/// One heading to export.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Section {
    /// How deep it is: 1 for the exported heading itself.
    pub level: usize,
    /// Its title.
    pub title: Vec<Span>,
    /// Its keyword, dates and tags, one line; empty without any.
    pub details: String,
    /// Its text, without drawers.
    pub blocks: Vec<Block>,
}

/// Heading `index` of `doc` and everything under it.
#[must_use]
pub fn sections(doc: &Document, index: usize) -> Vec<Section> {
    let Some(top) = doc.heading(index) else {
        return Vec::new();
    };
    doc.headings()[index..]
        .iter()
        .take_while(|h| h.index == index || h.level > top.level)
        .map(|h| Section {
            level: h.level + 1 - top.level,
            title: dated(render::title_spans(&h.title)),
            details: details(h),
            blocks: tidy(render::blocks(doc.body_text(h.index))),
        })
        .collect()
}

/// The line under a title.
fn details(h: &Heading) -> String {
    let mut parts: Vec<String> = Vec::new();
    parts.extend(h.keyword.clone());
    parts.extend(h.priority.as_ref().map(|p| format!("Priority {p}")));
    parts.extend(h.dedicated_timestamps.iter().map(when));
    let mut date = |name, ts: Option<&Timestamp>| {
        parts.extend(ts.map(|ts| format!("{name}: {}", when(ts))));
    };
    date("Scheduled", h.planning.scheduled.as_ref());
    date("Deadline", h.planning.deadline.as_ref());
    if !h.tags.is_empty() {
        parts.push(format!("Tags: {}", h.tags.join(", ")));
    }
    parts.join(" · ")
}

/// A timestamp in words: `Tue 5 Jan 2027, 10:00–11:30, every week`.
#[must_use]
pub fn when(ts: &Timestamp) -> String {
    let day = |d: NaiveDate| d.format("%a %-d %b %Y").to_string();
    let mut out = day(ts.date);
    if let Some(t) = ts.time {
        let _ = write!(out, ", {}", t.format("%H:%M"));
    }
    match (ts.range_end, ts.end_time) {
        (Some(d), t) => {
            let _ = write!(out, " – {}", day(d));
            if let Some(t) = t {
                let _ = write!(out, ", {}", t.format("%H:%M"));
            }
        }
        (None, Some(t)) => {
            let _ = write!(out, "–{}", t.format("%H:%M"));
        }
        (None, None) => {}
    }
    if let Some(r) = &ts.repeater {
        let unit = match r.unit {
            TimeUnit::Hour => "hour",
            TimeUnit::Day => "day",
            TimeUnit::Week => "week",
            TimeUnit::Month => "month",
            TimeUnit::Year => "year",
        };
        if r.value == 1 {
            let _ = write!(out, ", every {unit}");
        } else {
            let _ = write!(out, ", every {} {unit}s", r.value);
        }
    }
    out
}

/// Spans with their timestamps in words.
fn dated(mut spans: Vec<Span>) -> Vec<Span> {
    for s in spans.iter_mut().filter(|s| s.style.date) {
        for (range, ts) in Timestamp::scan(&s.text).into_iter().rev() {
            s.text.replace_range(range, &when(&ts));
        }
    }
    spans
}

/// Blocks without drawers, timestamps in words.
fn tidy(blocks: Vec<Block>) -> Vec<Block> {
    blocks
        .into_iter()
        .filter_map(|b| {
            Some(match b {
                Block::Drawer { .. } => return None,
                Block::Paragraph(spans) => Block::Paragraph(dated(spans)),
                Block::Quote(inner) => Block::Quote(tidy(inner)),
                Block::ListItem {
                    bullet,
                    checkbox,
                    offset,
                    children,
                } => Block::ListItem {
                    bullet,
                    checkbox,
                    offset,
                    children: tidy(children),
                },
                Block::Table(rows) => Block::Table(
                    rows.into_iter()
                        .map(|cells| cells.into_iter().map(dated).collect())
                        .collect(),
                ),
                b @ (Block::Code { .. } | Block::Rule | Block::Image { .. }) => b,
            })
        })
        .collect()
}

/// Every picture's path as written, in order, each once.
#[must_use]
pub fn pictures(sections: &[Section]) -> Vec<String> {
    fn add(blocks: &[Block], out: &mut Vec<String>) {
        for b in blocks {
            match b {
                Block::Image { path, .. } if !out.contains(path) => out.push(path.clone()),
                Block::ListItem { children, .. } | Block::Quote(children) => add(children, out),
                _ => {}
            }
        }
    }
    let mut out = Vec::new();
    for s in sections {
        add(&s.blocks, &mut out);
    }
    out
}

/// Whether a link means something on another computer.
#[must_use]
pub fn travels(link: &str) -> bool {
    ["https://", "http://", "mailto:"]
        .iter()
        .any(|p| link.starts_with(p))
}

/// `sections` as Markdown. `picture` gives where a picture's copy is,
/// relative to the Markdown file, or `None` when there is none.
#[must_use]
pub fn markdown(sections: &[Section], picture: &dyn Fn(&str) -> Option<String>) -> String {
    let mut parts = Vec::new();
    for s in sections {
        let title = inline(&s.title, false);
        parts.push(format!("{} {}", "#".repeat(s.level.min(6)), title.trim()));
        if !s.details.is_empty() {
            parts.push(format!("*{}*", escape(&s.details)));
        }
        let text = markdown_blocks(&s.blocks, picture);
        if !text.is_empty() {
            parts.push(text);
        }
    }
    let mut out = parts.join("\n\n");
    out.push('\n');
    out
}

/// `text` indented by `by`, but for its first line and empty ones.
fn hang(text: &str, by: &str) -> String {
    let mut out = String::new();
    for (n, l) in text.lines().enumerate() {
        if n > 0 {
            out.push('\n');
            if !l.is_empty() {
                out.push_str(by);
            }
        }
        out.push_str(l);
    }
    out
}

fn markdown_blocks(blocks: &[Block], picture: &dyn Fn(&str) -> Option<String>) -> String {
    let mut out = String::new();
    let mut last_item = false;
    for b in blocks {
        let item = matches!(b, Block::ListItem { .. });
        let text = match b {
            Block::Paragraph(spans) => inline(spans, true),
            Block::Code { language, text } => {
                // Longer than any fence in the code itself.
                let inner = text
                    .lines()
                    .map(|l| l.trim_start().chars().take_while(|c| *c == '`').count())
                    .max();
                let fence = "`".repeat(inner.unwrap_or(0).max(2) + 1);
                let language = language.as_deref().unwrap_or_default();
                format!("{fence}{language}\n{text}\n{fence}")
            }
            Block::Quote(inner) => markdown_blocks(inner, picture)
                .lines()
                .map(|l| format!("> {l}").trim_end().to_string())
                .collect::<Vec<_>>()
                .join("\n"),
            Block::Rule => "---".to_string(),
            Block::Image { path, .. } => {
                let name = path.rsplit('/').next().unwrap_or(path);
                match picture(path) {
                    Some(link) => format!("![{}]({})", escape(name), target(&link)),
                    None => format!("*Picture missing: {}*", escape(name)),
                }
            }
            Block::ListItem {
                bullet,
                checkbox,
                children,
                ..
            } => {
                let bullet = if bullet.ends_with(['.', ')']) {
                    bullet
                } else {
                    "-"
                };
                let mark = match checkbox {
                    Some('X' | 'x') => "[x] ",
                    Some(_) => "[ ] ",
                    None => "",
                };
                let split = children
                    .iter()
                    .position(|b| matches!(b, Block::ListItem { .. }))
                    .unwrap_or(children.len());
                let own = markdown_blocks(&children[..split], picture);
                let nested = markdown_blocks(&children[split..], picture);
                let between = if own.is_empty() || nested.is_empty() {
                    ""
                } else {
                    "\n"
                };
                let inner = format!("{mark}{own}{between}{nested}");
                let by = " ".repeat(bullet.chars().count() + 1);
                format!("{bullet} {}", hang(&inner, &by))
            }
            Block::Table(rows) => table(rows),
            Block::Drawer { .. } => continue,
        };
        if !out.is_empty() {
            out.push_str(if item && last_item { "\n" } else { "\n\n" });
        }
        out.push_str(&text);
        last_item = item;
    }
    out
}

/// A table; Markdown's always have a first row of titles.
fn table(rows: &[Vec<Vec<Span>>]) -> String {
    let columns = rows.iter().map(Vec::len).max().unwrap_or(0);
    let mut lines = Vec::new();
    for (n, row) in rows.iter().enumerate() {
        let mut line = String::from("|");
        for c in 0..columns {
            let cell = row.get(c).map_or_else(String::new, |c| inline(c, false));
            let _ = write!(line, " {} |", cell.trim().replace('|', "\\|"));
        }
        lines.push(line);
        if n == 0 {
            lines.push(format!("|{}", " --- |".repeat(columns)));
        }
    }
    lines.join("\n")
}

/// A link's target as Markdown wants it.
fn target(link: &str) -> String {
    if link.contains(|c: char| c.is_whitespace() || "()<>".contains(c)) {
        format!("<{}>", link.replace('<', "%3C").replace('>', "%3E"))
    } else {
        link.to_string()
    }
}

/// `text` with the characters Markdown would act on made plain.
fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut before = ' ';
    let mut rest = text.chars().peekable();
    while let Some(c) = rest.next() {
        let special = match c {
            '\\' | '`' | '*' | '[' | ']' | '<' | '~' => true,
            // In the middle of a word it is only itself.
            '_' => !(before.is_alphanumeric() && rest.peek().is_some_and(|n| n.is_alphanumeric())),
            '&' => rest.peek().is_some_and(|n| n.is_alphabetic() || *n == '#'),
            _ => false,
        };
        if special {
            out.push('\\');
        }
        out.push(c);
        before = c;
    }
    out
}

/// A line that would start a heading, list, quote or rule, made plain.
fn plain_start(line: &str) -> String {
    let rest = line.trim_start();
    let digits = rest.chars().take_while(char::is_ascii_digit).count();
    let after = &rest[digits..];
    if digits > 0
        && after.starts_with(['.', ')'])
        && (after.len() == 1 || after[1..].starts_with(' '))
    {
        return format!("{}\\{after}", &rest[..digits]);
    }
    let marks = rest.starts_with(['#', '>', '='])
        || (rest.starts_with(['-', '+'])
            && (rest.len() == 1 || rest[1..].starts_with([' ', '-', '+'])));
    if marks {
        format!("\\{rest}")
    } else {
        rest.to_string()
    }
}

/// Spans as Markdown. `lines` keeps their line breaks (else they are
/// spaces) and makes what starts a line plain.
fn inline(spans: &[Span], lines: bool) -> String {
    /// The marks around text, the outermost first.
    const MARKS: [(&str, &str); 4] = [("**", "**"), ("*", "*"), ("~~", "~~"), ("<u>", "</u>")];
    let mut out = String::new();
    let mut open: Vec<usize> = Vec::new();
    let mut link: Option<&str> = None;
    // Marks may not have a space inside them: closing ones go before it.
    let close = |out: &mut String, open: &mut Vec<usize>, keep: usize, end: Option<&str>| {
        let words = out.trim_end().len();
        let space = out.split_off(words);
        while open.len() > keep {
            out.push_str(open.pop().map_or("", |m| MARKS[m].1));
        }
        if let Some(l) = end {
            let _ = write!(out, "]({})", target(l));
        }
        out.push_str(&space);
    };
    for s in spans {
        let st = s.style;
        let want = [st.bold, st.italic, st.strike, st.underline];
        let to = s.link.as_deref().filter(|l| travels(l));
        // A link goes around the marks in it.
        if to != link {
            close(&mut out, &mut open, 0, link);
            link = None;
        }
        if let Some(n) = open.iter().position(|m| !want[*m]) {
            close(&mut out, &mut open, n, None);
        }
        let words = s.text.trim_start();
        if words.is_empty() {
            out.push_str(&s.text);
            continue;
        }
        out.push_str(&s.text[..s.text.len() - words.len()]);
        if to != link {
            out.push('[');
            link = to;
        }
        for (m, on) in want.iter().enumerate() {
            if *on && !open.contains(&m) {
                out.push_str(MARKS[m].0);
                open.push(m);
            }
        }
        if st.code {
            let mark = if words.contains('`') { "``" } else { "`" };
            let pad = if words.starts_with('`') || words.ends_with('`') {
                " "
            } else {
                ""
            };
            let _ = write!(out, "{mark}{pad}{words}{pad}{mark}");
        } else {
            out.push_str(&escape(words));
        }
    }
    close(&mut out, &mut open, 0, link);
    let out: Vec<String> = out
        .trim()
        .lines()
        .map(|l| {
            if lines {
                plain_start(l.trim_end())
            } else {
                l.trim().to_string()
            }
        })
        .collect();
    // Two spaces at a line's end keep the break.
    out.join(if lines { "  \n" } else { " " })
}

/// A file name for an export of `title`, without an extension.
#[must_use]
pub fn file_name(title: &str) -> String {
    let words = text_of(&render::title_spans(title));
    let safe: String = words
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => ' ',
            c if c.is_control() => ' ',
            c => c,
        })
        .take(80)
        .collect();
    let safe = safe.split_whitespace().collect::<Vec<_>>().join(" ");
    let safe = safe.trim_matches(['.', ' ']);
    if safe.is_empty() {
        "Note".into()
    } else {
        safe.into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Keywords;

    fn export(text: &str, index: usize) -> String {
        let doc = Document::parse(text, Keywords::default());
        markdown(&sections(&doc, index), &|p| {
            (p != "gone.png").then(|| format!("note-files/{p}"))
        })
    }

    #[test]
    fn a_heading_goes_with_everything_under_it() {
        // S32 R1, R2.
        let text = "* before\n** TODO [#A] Trip to *Riga* :travel:family:\n\
                    SCHEDULED: <2027-01-05 Tue 10:00-11:30 +1w> DEADLINE: <2027-01-09 Sat>\n\
                    :PROPERTIES:\n:ID: 1\n:END:\n:LOGBOOK:\n- note\n:END:\n\
                    Pack.\n:SECRET:\nx\n:END:\n**** Bags\n*** Later\n** after\n";
        assert_eq!(
            export(text, 1),
            "# Trip to **Riga**\n\n\
             *TODO · Priority A · Scheduled: Tue 5 Jan 2027, 10:00–11:30, every week · \
             Deadline: Sat 9 Jan 2027 · Tags: travel, family*\n\n\
             Pack.\n\n### Bags\n\n## Later\n"
        );
        assert_eq!(export(text, 99), "\n");
    }

    #[test]
    fn blocks_as_markdown() {
        // S32 R2, R3.
        let text = "* a\n- one\n  - [X] deep\n  - [ ] open\n- two\n\n  more\n\n\
                    1. first\n2. second\n\n\
                    | Name | N |\n|------+---|\n| x\\vert{} | =a= |\n| y |\n\n\
                    #+begin_src rust\nlet a = \"```\";\n```\n#+end_src\n\n\
                    #+begin_quote\nWise.\n\nWords.\n#+end_quote\n\n\
                    -----\n\n[[file:p.png]]\n\n[[file:gone.png]]\n";
        let md = export(text, 0);
        assert!(
            md.starts_with("# a\n\n- one\n  - [x] deep\n  - [ ] open\n- two\n\n  more\n"),
            "{md}"
        );
        for part in [
            "\n1. first\n2. second\n",
            "\n| Name | N |\n| --- | --- |\n| x",
            " | `a` |\n| y |  |\n",
            "\n````rust\nlet a = \"```\";\n```\n````\n",
            "\n> Wise.\n>\n> Words.\n",
            "\n---\n",
            "\n![p.png](note-files/p.png)\n",
            "\n*Picture missing: gone.png*\n",
        ] {
            assert!(md.contains(part), "{part:?} not in\n{md}");
        }
    }

    #[test]
    fn words_keep_their_looks_and_nothing_else_is_markup() {
        let md = |text: &str| {
            let all = export(&format!("* a\n{text}\n"), 0);
            all.strip_prefix("# a").unwrap().trim().to_string()
        };
        assert_eq!(md("*bold /it/ x* y"), "**bold *it* x** y");
        assert_eq!(
            md("+old+ _new_ ~c_d~ =`q`="),
            "~~old~~ <u>new</u> `c_d` `` `q` ``"
        );
        assert_eq!(
            md("[[https://x.org/a (b)][the /site/ here]], https://y.org"),
            "[the *site* here](<https://x.org/a (b)>), https://y.org"
        );
        // Links only this computer knows stay words.
        assert_eq!(md("[[id:12][plan]] [[file:a.pdf][pdf]]"), "plan pdf");
        assert_eq!(md("one\ntwo"), "one  \ntwo");
        assert_eq!(
            md("a [b] snake_case _x 2 < 3 AT&T &amp;"),
            "a \\[b\\] snake_case \\_x 2 \\< 3 AT\\&T \\&amp;"
        );
        assert_eq!(md("x\n> y"), "x  \n\\> y");
        assert_eq!(md("# no heading"), "");
        assert_eq!(md("see <2027-01-05 Tue>"), "see Tue 5 Jan 2027");
    }

    #[test]
    fn pictures_are_listed_once() {
        let text = "* a\n[[file:p.png]]\n- [[file:q.jpg]]\n** b\n[[file:p.png]]\n";
        let doc = Document::parse(text, Keywords::default());
        assert_eq!(pictures(&sections(&doc, 0)), ["p.png", "q.jpg"]);
    }

    #[test]
    fn file_names_are_safe() {
        assert_eq!(file_name("Plan: *A/B* <x>?"), "Plan A B x");
        assert_eq!(file_name("..."), "Note");
        assert_eq!(file_name("旅行 планы"), "旅行 планы");
        assert_eq!(file_name(&"x".repeat(200)).len(), 80);
    }
}
