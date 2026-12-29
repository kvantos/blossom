//! Note text for other programs: a selection cut out of a read view's
//! blocks, and blocks as plain text and HTML (S27).
//!
//! A *piece* is a run of text the read view draws on its own: a paragraph,
//! a code block, a drawer or a table's cell. Pieces are numbered in reading
//! order; [`Place`] is a byte offset in one.

use std::fmt::Write as _;

use crate::render::{Block, Span};

/// A place in the text of a read view.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Place {
    /// Which piece.
    pub piece: usize,
    /// The byte offset in its text.
    pub at: usize,
}

/// The text of a paragraph's spans.
#[must_use]
pub fn text_of(spans: &[Span]) -> String {
    spans.iter().map(|s| s.text.as_str()).collect()
}

/// What a drawer's piece says.
#[must_use]
pub fn drawer_text(name: &str, text: &str) -> String {
    format!(":{name}:\n{text}")
}

/// Every piece's text, in order.
#[must_use]
pub fn pieces(blocks: &[Block]) -> Vec<String> {
    let mut out = Vec::new();
    for b in blocks {
        match b {
            Block::Paragraph(spans) => out.push(text_of(spans)),
            Block::Code { text, .. } => out.push(text.clone()),
            Block::Drawer { name, text } => out.push(drawer_text(name, text)),
            Block::ListItem { children, .. } | Block::Quote(children) => {
                out.extend(pieces(children));
            }
            Block::Table(rows) => {
                out.extend(rows.iter().flatten().map(|c| text_of(c)));
            }
            Block::Rule | Block::Image { .. } => {}
        }
    }
    out
}

/// `at` moved back to the start of a character of `text`.
fn floor(text: &str, at: usize) -> usize {
    let mut at = at.min(text.len());
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    at
}

/// Cuts a selection out of blocks, counting pieces as it goes.
struct Cutter {
    from: Place,
    to: Place,
    next: usize,
}

impl Cutter {
    /// The selected part of the next piece, `len` bytes long.
    fn part(&mut self, text: &str) -> Option<std::ops::Range<usize>> {
        let n = self.next;
        self.next += 1;
        if n < self.from.piece || n > self.to.piece {
            return None;
        }
        let start = if n == self.from.piece {
            self.from.at
        } else {
            0
        };
        let end = if n == self.to.piece {
            self.to.at
        } else {
            text.len()
        };
        let (start, end) = (floor(text, start), floor(text, end));
        (start < end).then_some(start..end)
    }

    fn spans(&mut self, spans: &[Span]) -> Option<Vec<Span>> {
        let part = self.part(&text_of(spans))?;
        let mut at = 0;
        let mut out = Vec::new();
        for s in spans {
            let (start, end) = (at.max(part.start), (at + s.text.len()).min(part.end));
            if start < end {
                out.push(Span {
                    text: s.text[start - at..end - at].to_string(),
                    ..s.clone()
                });
            }
            at += s.text.len();
        }
        Some(out)
    }

    /// Whether a block without text here lies inside the selection.
    fn inside(&self) -> bool {
        (self.next > self.from.piece || self.from == Place::default()) && self.next <= self.to.piece
    }

    fn blocks(&mut self, blocks: &[Block]) -> Vec<Block> {
        blocks.iter().filter_map(|b| self.block(b)).collect()
    }

    fn block(&mut self, b: &Block) -> Option<Block> {
        match b {
            Block::Paragraph(spans) => self.spans(spans).map(Block::Paragraph),
            Block::Code { language, text } => self.part(text).map(|r| Block::Code {
                language: language.clone(),
                text: text[r].to_string(),
            }),
            Block::Drawer { name, text } => {
                let shown = drawer_text(name, text);
                self.part(&shown).map(|r| Block::Code {
                    language: None,
                    text: shown[r].to_string(),
                })
            }
            Block::ListItem {
                bullet,
                checkbox,
                offset,
                children,
            } => {
                let children = self.blocks(children);
                (!children.is_empty()).then(|| Block::ListItem {
                    bullet: bullet.clone(),
                    checkbox: *checkbox,
                    offset: *offset,
                    children,
                })
            }
            Block::Quote(children) => {
                let children = self.blocks(children);
                (!children.is_empty()).then_some(Block::Quote(children))
            }
            Block::Table(rows) => {
                let rows: Vec<Vec<Vec<Span>>> = rows
                    .iter()
                    .map(|cells| {
                        cells
                            .iter()
                            .map(|c| self.spans(c).unwrap_or_default())
                            .collect::<Vec<_>>()
                    })
                    .filter(|cells: &Vec<Vec<Span>>| cells.iter().any(|c| !c.is_empty()))
                    .collect();
                (!rows.is_empty()).then_some(Block::Table(rows))
            }
            Block::Rule | Block::Image { .. } => self.inside().then(|| b.clone()),
        }
    }
}

/// The part of `blocks` between two places (in either order). A selection
/// inside one piece comes without the list or quote around it, so a word
/// copied from an item is just that word.
#[must_use]
pub fn cut(blocks: &[Block], a: Place, b: Place) -> Vec<Block> {
    let (from, to) = (a.min(b), a.max(b));
    let mut out = Cutter { from, to, next: 0 }.blocks(blocks);
    if from.piece == to.piece {
        while let [Block::ListItem { children, .. } | Block::Quote(children)] = &mut out[..] {
            out = std::mem::take(children);
        }
        if let [Block::Table(rows)] = &out[..] {
            let cell = rows.iter().flatten().find(|c| !c.is_empty()).cloned();
            out = cell.map(Block::Paragraph).into_iter().collect();
        }
    }
    out
}

/// `blocks` as plain text: bullets and numbers in front of items, tabs
/// between a table's cells, code as written, an empty line between
/// paragraphs. Pictures are left out.
#[must_use]
pub fn plain(blocks: &[Block]) -> String {
    let mut out = String::new();
    let mut last_item = false;
    for b in blocks {
        let item = matches!(b, Block::ListItem { .. });
        let text = match b {
            Block::Paragraph(spans) => text_of(spans),
            Block::Code { text, .. } => text.clone(),
            Block::Drawer { name, text } => drawer_text(name, text),
            Block::Quote(children) => plain(children),
            Block::ListItem {
                bullet,
                checkbox,
                children,
                ..
            } => {
                let mut lead = format!("{bullet} ");
                let deep = " ".repeat(lead.chars().count());
                if let Some(c) = checkbox {
                    let _ = write!(lead, "[{c}] ");
                }
                let inner = plain_item(children);
                let mut lines = inner.lines();
                let mut s = lead + lines.next().unwrap_or_default();
                for l in lines {
                    s.push('\n');
                    if !l.is_empty() {
                        s.push_str(&deep);
                        s.push_str(l);
                    }
                }
                s
            }
            Block::Table(rows) => rows
                .iter()
                .map(|cells| {
                    let cells: Vec<String> = cells.iter().map(|c| text_of(c)).collect();
                    cells.join("\t")
                })
                .collect::<Vec<_>>()
                .join("\n"),
            Block::Rule => "-----".to_string(),
            Block::Image { .. } => continue,
        };
        if !out.is_empty() {
            out.push_str(if item && last_item { "\n" } else { "\n\n" });
        }
        out.push_str(&text);
        last_item = item;
    }
    out
}

/// An item's own blocks: a list under its text follows on the next line.
fn plain_item(children: &[Block]) -> String {
    let split = children
        .iter()
        .position(|b| matches!(b, Block::ListItem { .. }))
        .unwrap_or(children.len());
    let (own, nested) = children.split_at(split);
    let (own, nested) = (plain(own), plain(nested));
    match (own.is_empty(), nested.is_empty()) {
        (false, false) => format!("{own}\n{nested}"),
        (true, _) => nested,
        (_, true) => own,
    }
}

/// `text` for HTML, line breaks kept.
fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn html_spans(spans: &[Span]) -> String {
    let mut out = String::new();
    for s in spans {
        let mut text = escape(&s.text).replace('\n', "<br>");
        let style = s.style;
        for (on, tag) in [
            (style.code, "code"),
            (style.strike, "s"),
            (style.underline, "u"),
            (style.italic, "i"),
            (style.bold, "b"),
        ] {
            if on {
                text = format!("<{tag}>{text}</{tag}>");
            }
        }
        // Only links that mean something elsewhere: a file on this
        // computer stays its words.
        match &s.link {
            Some(l)
                if ["https://", "http://", "mailto:"]
                    .iter()
                    .any(|p| l.starts_with(p)) =>
            {
                let _ = write!(out, "<a href=\"{}\">{text}</a>", escape(l));
            }
            _ => out.push_str(&text),
        }
    }
    out
}

/// `blocks` as HTML an email program or a word processor understands.
#[must_use]
pub fn html(blocks: &[Block]) -> String {
    let mut out = String::new();
    // The list open now: its tag.
    let mut list: Option<&str> = None;
    for b in blocks {
        let want = match b {
            Block::ListItem { bullet, .. } if bullet.ends_with(['.', ')']) => Some("ol"),
            Block::ListItem { .. } => Some("ul"),
            _ => None,
        };
        if want != list {
            if let Some(tag) = list {
                let _ = write!(out, "</{tag}>");
            }
            match (want, b) {
                (Some("ol"), Block::ListItem { bullet, .. }) => {
                    let start = bullet.trim_end_matches(['.', ')']);
                    if start == "1" || start.parse::<u32>().is_err() {
                        out.push_str("<ol>");
                    } else {
                        let _ = write!(out, "<ol start=\"{start}\">");
                    }
                }
                (Some(tag), _) => {
                    let _ = write!(out, "<{tag}>");
                }
                _ => {}
            }
            list = want;
        }
        match b {
            Block::Paragraph(spans) => {
                let _ = write!(out, "<p>{}</p>", html_spans(spans));
            }
            Block::ListItem {
                checkbox, children, ..
            } => {
                out.push_str("<li>");
                match checkbox {
                    Some('X') => out.push_str("☑ "),
                    Some(_) => out.push_str("☐ "),
                    None => {}
                }
                // The item's first paragraph sits on its line.
                match children.split_first() {
                    Some((Block::Paragraph(spans), rest)) => {
                        out.push_str(&html_spans(spans));
                        out.push_str(&html(rest));
                    }
                    _ => out.push_str(&html(children)),
                }
                out.push_str("</li>");
            }
            Block::Code { text, .. } => {
                let _ = write!(out, "<pre><code>{}</code></pre>", escape(text));
            }
            Block::Drawer { name, text } => {
                let text = escape(&drawer_text(name, text));
                let _ = write!(out, "<pre>{text}</pre>");
            }
            Block::Quote(children) => {
                let _ = write!(out, "<blockquote>{}</blockquote>", html(children));
            }
            Block::Table(rows) => {
                out.push_str("<table border=\"1\" cellspacing=\"0\" cellpadding=\"4\">");
                for cells in rows {
                    out.push_str("<tr>");
                    for c in cells {
                        let _ = write!(out, "<td>{}</td>", html_spans(c));
                    }
                    out.push_str("</tr>");
                }
                out.push_str("</table>");
            }
            Block::Rule => out.push_str("<hr>"),
            Block::Image { .. } => {}
        }
    }
    if let Some(tag) = list {
        let _ = write!(out, "</{tag}>");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::blocks;

    const NOTE: &str = "Read *this* first.\n\n- one\n- [X] two\n  1. deep\n- three\n\n\
                        #+begin_src sh\nls -la\n#+end_src\n\n| a | b |\n| c | d |\n";

    fn at(piece: usize, at: usize) -> Place {
        Place { piece, at }
    }

    #[test]
    fn pieces_are_numbered_in_reading_order() {
        assert_eq!(
            pieces(&blocks(NOTE)),
            [
                "Read this first.",
                "one",
                "two",
                "deep",
                "three",
                "ls -la",
                "a",
                "b",
                "c",
                "d"
            ]
        );
    }

    #[test]
    fn a_word_comes_alone_and_a_stretch_with_its_bullets() {
        // S27 R4, R6.
        let b = blocks(NOTE);
        assert_eq!(plain(&cut(&b, at(1, 0), at(1, 3))), "one");
        assert_eq!(plain(&cut(&b, at(5, 0), at(5, 6))), "ls -la");
        assert_eq!(plain(&cut(&b, at(8, 0), at(8, 1))), "c");
        // Either direction gives the same.
        let part = cut(&b, at(4, 5), at(0, 5));
        assert_eq!(part, cut(&b, at(0, 5), at(4, 5)));
        assert_eq!(
            plain(&part),
            "this first.\n\n- one\n- [X] two\n  1. deep\n- three"
        );
        assert_eq!(plain(&cut(&b, at(6, 0), at(9, 1))), "a\tb\nc\td");
        assert_eq!(cut(&b, at(1, 2), at(1, 2)), []);
    }

    #[test]
    fn cuts_keep_whole_characters() {
        let b = blocks("学习中文");
        // Inside a character: back to its start, never a panic.
        assert_eq!(plain(&cut(&b, at(0, 1), at(0, 7))), "学习");
        assert_eq!(plain(&cut(&b, at(0, 0), at(9, 99))), "学习中文");
    }

    #[test]
    fn html_keeps_the_formatting() {
        let b = blocks(NOTE);
        assert_eq!(
            html(&cut(&b, at(0, 0), at(5, 6))),
            "<p>Read <b>this</b> first.</p><ul><li>one</li><li>☑ two<ol><li>deep</li></ol></li>\
             <li>three</li></ul><pre><code>ls -la</code></pre>"
        );
        assert_eq!(
            html(&blocks(
                "a < b & [[https://x.org/?a=1&b=2][site]] [[file:x.org][local]]"
            )),
            "<p>a &lt; b &amp; <a href=\"https://x.org/?a=1&amp;b=2\">site</a> local</p>"
        );
        assert_eq!(
            html(&blocks("3. x\n4. y")),
            "<ol start=\"3\"><li>x</li><li>y</li></ol>"
        );
    }
}
