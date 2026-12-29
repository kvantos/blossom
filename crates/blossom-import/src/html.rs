//! HTML email bodies to Org text (S20 R1). Emails' HTML is rarely
//! well-formed, so this is a forgiving tag scanner, not a parser: it keeps
//! paragraphs, line breaks, headings, lists, links, quotes, bold, italic,
//! code and simple tables, and drops scripts, styles, images (remote ones
//! are tracking pixels as often as not) and everything it doesn't know.

use std::fmt::Write as _;

/// `html` as Org text: blocks separated by blank lines, no trailing blank
/// line. No line starts with `*`, so the text never makes headings.
#[must_use]
pub fn to_org(html: &str) -> String {
    let mut w = Writer::default();
    let mut rest = html;
    while !rest.is_empty() {
        match rest.find('<') {
            None => {
                w.text(rest);
                break;
            }
            Some(i) => {
                w.text(&rest[..i]);
                rest = &rest[i..];
                // Comments and doctypes.
                if let Some(after) = rest.strip_prefix("<!--") {
                    rest = after.find("-->").map_or("", |e| &after[e + 3..]);
                    continue;
                }
                let Some(end) = tag_end(rest) else {
                    // A tag cut off (`<p` at the end) goes; a lone `<` is
                    // text.
                    if rest[1..].starts_with(|c: char| c.is_ascii_alphabetic() || c == '/') {
                        rest = rest[1..].find('<').map_or("", |i| &rest[i + 1..]);
                    } else {
                        w.text("<");
                        rest = &rest[1..];
                    }
                    continue;
                };
                let tag = Tag::parse(&rest[1..end]);
                rest = &rest[end + 1..];
                // Skip what scripts and styles hold, up to their end tag.
                if !tag.closing
                    && matches!(tag.name.as_str(), "script" | "style" | "head" | "title")
                {
                    let close = format!("</{}", tag.name);
                    rest = find_ci(rest, &close)
                        .and_then(|i| rest[i..].find('>').map(|j| &rest[i + j + 1..]))
                        .unwrap_or("");
                    continue;
                }
                w.tag(&tag);
            }
        }
    }
    w.finish()
}

/// Whether `line` would be an Org heading: stars, then a space or nothing.
#[must_use]
pub fn makes_heading(line: &str) -> bool {
    let rest = line.trim_start_matches('*');
    rest.len() < line.len() && (rest.is_empty() || rest.starts_with([' ', '\t']))
}

/// The index of the `>` closing the tag that starts `s` (at `<`), minding
/// quoted attribute values.
fn tag_end(s: &str) -> Option<usize> {
    let mut quote: Option<char> = None;
    for (i, c) in s.char_indices().skip(1) {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (None, '"' | '\'') => quote = Some(c),
            (None, '>') => return Some(i),
            (None, '<') => return None,
            _ => {}
        }
    }
    None
}

/// Where `needle` (lower case) first occurs in `hay`, in any letter case.
fn find_ci(hay: &str, needle: &str) -> Option<usize> {
    hay.to_ascii_lowercase().find(needle)
}

/// One tag: its name in lower case, whether it closes, and its `href`.
struct Tag {
    name: String,
    closing: bool,
    href: Option<String>,
}

impl Tag {
    fn parse(inner: &str) -> Tag {
        let inner = inner.trim();
        let (closing, inner) = match inner.strip_prefix('/') {
            Some(rest) => (true, rest),
            None => (false, inner),
        };
        let name: String = inner
            .chars()
            .take_while(char::is_ascii_alphanumeric)
            .collect::<String>()
            .to_ascii_lowercase();
        Tag {
            href: attribute(inner, "href"),
            name,
            closing,
        }
    }
}

/// The value of attribute `name` in a tag's inside.
fn attribute(inner: &str, name: &str) -> Option<String> {
    let lower = inner.to_ascii_lowercase();
    let mut from = 0;
    while let Some(i) = lower[from..].find(name) {
        let at = from + i;
        from = at + name.len();
        let before_ok = at == 0 || lower.as_bytes()[at - 1].is_ascii_whitespace();
        let after = inner[from..].trim_start();
        let Some(value) = after.strip_prefix('=').map(str::trim_start) else {
            continue;
        };
        if !before_ok {
            continue;
        }
        let v = match value.chars().next() {
            Some(q @ ('"' | '\'')) => value[1..].split(q).next().unwrap_or(""),
            _ => value
                .split(|c: char| c.is_whitespace() || c == '>')
                .next()
                .unwrap_or(""),
        };
        return Some(entities(v));
    }
    None
}

/// Decodes the common character references.
fn entities(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let end = rest[1..].find(';').map(|e| e + 1).filter(|e| *e <= 10);
        let decoded = end.and_then(|e| entity(&rest[1..e]).map(|c| (c, e)));
        if let Some((c, e)) = decoded {
            out.push(c);
            rest = &rest[e + 1..];
        } else {
            out.push('&');
            rest = &rest[1..];
        }
    }
    out.push_str(rest);
    out
}

fn entity(name: &str) -> Option<char> {
    if let Some(num) = name.strip_prefix('#') {
        let n = match num.strip_prefix(['x', 'X']) {
            Some(hex) => u32::from_str_radix(hex, 16).ok()?,
            None => num.parse().ok()?,
        };
        return char::from_u32(n);
    }
    Some(match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" => ' ',
        "ndash" => '–',
        "mdash" => '—',
        "hellip" => '…',
        "lsquo" => '‘',
        "rsquo" => '’',
        "ldquo" => '“',
        "rdquo" => '”',
        "laquo" => '«',
        "raquo" => '»',
        "copy" => '©',
        "euro" => '€',
        "bull" => '•',
        _ => return None,
    })
}

/// Builds the Org text.
#[derive(Default)]
struct Writer {
    out: String,
    /// The line being built.
    line: String,
    /// Open lists: whether each is numbered, and its count.
    lists: Vec<(bool, usize)>,
    /// Inside `<blockquote>`, how deep.
    quote: usize,
    /// Inside `<pre>`.
    pre: bool,
    /// Open links' targets.
    links: Vec<(String, usize)>,
    /// A table row's cells.
    cells: Option<Vec<String>>,
}

impl Writer {
    fn text(&mut self, raw: &str) {
        let decoded = entities(raw);
        if self.pre {
            for (i, part) in decoded.split('\n').enumerate() {
                if i > 0 {
                    self.end_line();
                }
                self.line.push_str(part);
            }
            return;
        }
        // Spaces only where the HTML had them; runs of them as one.
        let space = |line: &mut String| {
            if !line.is_empty() && !line.ends_with(' ') {
                line.push(' ');
            }
        };
        if decoded.starts_with(char::is_whitespace) {
            space(&mut self.line);
        }
        for (i, word) in decoded.split_whitespace().enumerate() {
            if i > 0 {
                space(&mut self.line);
            }
            self.line.push_str(word);
        }
        if decoded.ends_with(char::is_whitespace) {
            space(&mut self.line);
        }
    }

    fn mark(&mut self, m: &str) {
        self.line.push_str(m);
    }

    /// Ends the line being built (if any).
    fn end_line(&mut self) {
        let line = std::mem::take(&mut self.line);
        self.links_restart();
        let line = line.trim_end();
        if line.is_empty() && !self.pre {
            return;
        }
        let mut text = if self.lists.is_empty() {
            line.to_string()
        } else {
            let indent = "  ".repeat(self.lists.len() - 1);
            format!("{indent}{}", line.trim_start())
        };
        // A line never starts a heading, in a list either.
        if makes_heading(&text) {
            text.insert(0, ' ');
        }
        self.out.push_str(&text);
        self.out.push('\n');
    }

    /// Ends the block: the line, then a blank line (not right after a
    /// block's `#+begin_`).
    fn end_block(&mut self) {
        self.end_line();
        let after_begin = self
            .out
            .trim_end_matches('\n')
            .rsplit('\n')
            .next()
            .is_some_and(|l| l.starts_with("#+begin_"));
        if !self.out.is_empty() && !self.out.ends_with("\n\n") && !after_begin {
            self.out.push('\n');
        }
    }

    fn tag(&mut self, t: &Tag) {
        match (t.name.as_str(), t.closing) {
            ("br", _) | ("li", true) => self.end_line(),
            ("p" | "div" | "table" | "section" | "article" | "center", _) => self.end_block(),
            ("h1" | "h2" | "h3" | "h4" | "h5" | "h6", false) => {
                self.end_block();
                self.mark("*");
            }
            ("h1" | "h2" | "h3" | "h4" | "h5" | "h6", true) => {
                self.line = self.line.trim_end().to_string();
                self.mark("*");
                self.end_block();
            }
            ("b" | "strong", _) => self.emphasis('*'),
            ("i" | "em", _) => self.emphasis('/'),
            ("code" | "tt", _) if !self.pre => self.emphasis('~'),
            ("pre", false) => {
                self.end_block();
                self.out.push_str("#+begin_example\n");
                self.pre = true;
            }
            ("pre", true) => {
                self.end_line();
                self.pre = false;
                self.out.push_str("#+end_example\n\n");
            }
            ("ul" | "ol", false) => {
                self.end_line();
                if self.lists.is_empty() {
                    self.end_block();
                }
                self.lists.push((t.name == "ol", 0));
            }
            ("ul" | "ol", true) => {
                self.end_line();
                self.lists.pop();
                if self.lists.is_empty() {
                    self.end_block();
                }
            }
            ("li", false) => {
                self.end_line();
                let bullet = match self.lists.last_mut() {
                    Some((true, n)) => {
                        *n += 1;
                        format!("{n}. ")
                    }
                    _ => "- ".to_string(),
                };
                self.line.push_str(&bullet);
            }
            ("blockquote", false) => {
                self.end_block();
                self.out.push_str("#+begin_quote\n");
                self.quote += 1;
            }
            ("blockquote", true) => {
                self.end_line();
                self.quote = self.quote.saturating_sub(1);
                let kept = self.out.trim_end_matches('\n').len();
                self.out.truncate(kept);
                self.out.push_str("\n#+end_quote\n\n");
            }
            ("a", false) => {
                let start = self.line.len();
                self.links.push((t.href.clone().unwrap_or_default(), start));
            }
            ("a", true) => self.close_link(),
            ("tr", false) => self.cells = Some(Vec::new()),
            ("td" | "th", false) => self.end_cell(),
            ("tr", true) => {
                self.end_cell();
                if let Some(cells) = self.cells.take() {
                    let cells: Vec<String> = cells.into_iter().skip(1).collect();
                    if cells.iter().any(|c| !c.is_empty()) {
                        let _ = writeln!(self.out, "| {} |", cells.join(" | "));
                    }
                }
            }
            ("hr", _) => {
                self.end_block();
                self.out.push_str("-----\n\n");
            }
            _ => {}
        }
    }

    /// In a table row, the text so far is the last cell's.
    fn end_cell(&mut self) {
        if self.cells.is_some() {
            let text = std::mem::take(&mut self.line).trim().replace('|', "¦");
            self.links_restart();
            if let Some(cells) = &mut self.cells {
                cells.push(text);
            }
        }
    }

    fn emphasis(&mut self, m: char) {
        // Org needs the marker against a word: opening after a space or at
        // the start, closing before one.
        if self.line.ends_with(' ') && self.line.trim_end().ends_with(m) {
            return;
        }
        self.line.push(m);
    }

    /// The line was flushed: open links' labels go on from the new line's
    /// start, as their earlier text has gone out with the old one.
    fn links_restart(&mut self) {
        for link in &mut self.links {
            link.1 = 0;
        }
    }

    fn close_link(&mut self) {
        let Some((href, start)) = self.links.pop() else {
            return;
        };
        let mut start = start.min(self.line.len());
        while !self.line.is_char_boundary(start) {
            start -= 1;
        }
        let label = self.line[start..].trim().to_string();
        self.line.truncate(start);
        let href = href.trim();
        let link = if href.is_empty() || href.starts_with("javascript:") {
            label
        } else if label.is_empty() || label == href {
            format!("[[{href}]]")
        } else {
            format!("[[{href}][{}]]", label.replace(['[', ']'], ""))
        };
        if !self.line.is_empty() && !self.line.ends_with(' ') {
            self.line.push(' ');
        }
        self.line.push_str(&link);
    }

    fn finish(mut self) -> String {
        self.end_block();
        let mut out = self.out.trim_end().to_string();
        // At most one blank line in a row.
        while out.contains("\n\n\n") {
            out = out.replace("\n\n\n", "\n\n");
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paragraphs_lists_links_and_emphasis() {
        let html = "<html><head><title>x</title><style>p{color:red}</style></head><body>\
            <p>Hi&nbsp;Sergio,</p><p>See <a href=\"https://example.com/a?b=1&amp;c=2\">the \
            <b>plan</b></a> and <i>reply</i>.<br>Thanks</p>\
            <ul><li>one</li><li>two<ol><li>a</li></ol></li></ul>\
            <script>alert(1)</script><img src=\"https://t.example/px.gif\"></body></html>";
        assert_eq!(
            to_org(html),
            "Hi Sergio,\n\nSee [[https://example.com/a?b=1&c=2][the *plan*]] and /reply/.\nThanks\n\n\
             - one\n- two\n  1. a"
        );
    }

    #[test]
    fn quotes_code_tables_and_headings() {
        let html = "<h2>Notes</h2><blockquote><p>Earlier mail</p></blockquote>\
            <pre>fn x() {\n    1 &lt; 2\n}</pre>\
            <table><tr><th>Item</th><th>Price</th></tr><tr><td>Beans</td><td>€2</td></tr></table>\
            <p>* not a heading</p>";
        assert_eq!(
            to_org(html),
            "*Notes*\n\n#+begin_quote\nEarlier mail\n#+end_quote\n\n\
             #+begin_example\nfn x() {\n    1 < 2\n}\n#+end_example\n\n\
             | Item | Price |\n| Beans | €2 |\n\n * not a heading"
        );
    }

    #[test]
    fn a_line_in_a_list_never_starts_a_heading() {
        // S25 R4
        assert_eq!(
            to_org("<ul><li>Price<br>* without tax</li><li>Second</li></ul>"),
            "- Price\n * without tax\n- Second"
        );
        // Outside an item, and in a list inside another.
        assert_eq!(to_org("<ul>*\tx"), " * x");
        assert_eq!(
            to_org("<ul><li>a<ul><li>b<br>** c</li></ul></li></ul>"),
            "- a\n  - b\n  ** c"
        );
    }

    #[test]
    fn broken_html_is_still_read() {
        assert_eq!(to_org("a < b and <b>c"), "a < b and *c");
        assert!(makes_heading("* x") && makes_heading("**") && !makes_heading("*bold*"));
        assert_eq!(to_org("<p>x<!-- y --></p><p"), "x");
        assert_eq!(to_org("&#x263A; &#9731; &bogus; &"), "☺ ☃ &bogus; &");
        assert_eq!(to_org(""), "");
    }

    #[test]
    fn a_link_across_a_line_break() {
        // S25 R1: the line ends inside the link; its label is what follows.
        assert_eq!(
            to_org("Hello<a href=\"mailto:a@x\">Anna<br>Привет</a>"),
            "HelloAnna\n[[mailto:a@x][Привет]]"
        );
        assert_eq!(
            to_org("<a href=\"u\">one<p>two three</p>four</a> end"),
            "one\n\ntwo three\n\n[[u][four]] end"
        );
        assert_eq!(
            to_org("<table><tr><td>ab<a href=\"u\">cd</td><td>é</a></td></tr></table>"),
            "| abcd | [[u][é]] |"
        );
    }
}
