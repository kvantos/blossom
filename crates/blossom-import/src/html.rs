//! HTML email bodies to Org text (S20 R1). Emails' HTML is rarely
//! well-formed, so this is a forgiving tag scanner, not a parser: it keeps
//! paragraphs, line breaks, headings, lists, links, quotes, bold, italic,
//! code and simple tables, and drops scripts, styles, images (remote ones
//! are tracking pixels as often as not) and everything it doesn't know.

use std::fmt::Write as _;

use crate::emphasis::{self, Style};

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
    /// How many tags of each [`Style`] are open.
    styles: [usize; 3],
}

impl Writer {
    fn text(&mut self, raw: &str) {
        let decoded = entities(raw).replace(emphasis::is_mark, "");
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

    /// Ends the line being built (if any).
    fn end_line(&mut self) {
        let line = self.take_line();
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

    /// The line so far as Org text; the next one starts with the styles
    /// still open (S20 R1a).
    fn take_line(&mut self) -> String {
        let line = std::mem::take(&mut self.line);
        for s in Style::ALL {
            if self.styles[s as usize] > 0 {
                self.line.push(s.open());
            }
        }
        self.links_restart();
        if self.pre {
            line.replace(emphasis::is_mark, "")
        } else {
            emphasis::resolve(&line)
        }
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
                self.emphasis(Style::Bold, false);
            }
            ("h1" | "h2" | "h3" | "h4" | "h5" | "h6", true) => {
                self.emphasis(Style::Bold, true);
                self.end_block();
            }
            ("b" | "strong", closing) => self.emphasis(Style::Bold, closing),
            ("i" | "em", closing) => self.emphasis(Style::Italic, closing),
            ("code" | "tt", closing) => self.emphasis(Style::Code, closing),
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
                // In front of the styles still open; links start after it.
                self.line.insert_str(0, &bullet);
                for link in &mut self.links {
                    link.1 += bullet.len();
                }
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
            let text = self.take_line().trim().replace('|', "¦");
            if let Some(cells) = &mut self.cells {
                cells.push(text);
            }
        }
    }

    /// A style's tag. Only the outermost of one style counts, and an end
    /// without a start is nothing.
    fn emphasis(&mut self, style: Style, closing: bool) {
        let open = &mut self.styles[style as usize];
        if closing {
            if *open == 1 {
                self.line.push(style.close());
            }
            *open = open.saturating_sub(1);
        } else {
            if *open == 0 {
                self.line.push(style.open());
            }
            *open += 1;
        }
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
        let inside = self.line.split_off(start);
        // Styles that end or start inside the link do so around it.
        let net = Style::ALL.map(|s| (s, emphasis::net(&inside, s)));
        let words = inside.replace(emphasis::is_mark, "").trim().to_string();
        let href = href.replace(emphasis::is_mark, "");
        let href = href.trim();
        // An address as its own label needs none, bold or not.
        let label = if self.pre || words == href {
            words
        } else {
            emphasis::resolve(&inside)
        };
        for (s, n) in net {
            if n < 0 {
                self.line.push(s.close());
            }
        }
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
        for (s, n) in net {
            if n > 0 {
                self.line.push(s.open());
            }
        }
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
    fn labels_are_bold_without_their_space() {
        // S20 R1a: the header of a forwarded email, as Outlook, Apple Mail
        // and others write it.
        for html in [
            "<b>From: </b>Sergey",
            "<b>From:</b> Sergey",
            "<b>From:</b>Sergey",
            "<b>From:&nbsp;</b><span>Sergey</span>",
            "<b><span>From:</span></b><span> Sergey</span>",
            "<b> From:</b>\n Sergey",
            "<strong><b>From: </b></strong>Sergey",
        ] {
            assert_eq!(to_org(html), "*From:* Sergey", "{html}");
        }
        assert_eq!(
            to_org(
                "<p><b>From: </b>Anna<br><b>Sent: </b>Monday 12:30<br><b>To: </b><a href=\"mailto:s@x\">Sergey</a></p>"
            ),
            "*From:* Anna\n*Sent:* Monday 12:30\n*To:* [[mailto:s@x][Sergey]]"
        );
        assert_eq!(
            to_org("<table><tr><td><b>From: </b></td><td>Anna</td></tr></table>"),
            "| *From:* | Anna |"
        );
    }

    #[test]
    fn emphasis_org_can_read() {
        // S20 R1a.
        for (html, org) in [
            // Over a line break: each line on its own.
            ("<b>one<br>two</b> three", "*one*\n*two* three"),
            ("<b>a<br></b>b", "*a*\nb"),
            // Part of a word can't be; no space is put into it.
            ("un<b>like</b>ly", "unlikely"),
            ("12:<b>30</b>, <b>12:</b>30", "12:30, 12:30"),
            // Nothing in it.
            ("a<b></b> <b> </b>b", "a b"),
            // One in another, and in the wrong order.
            ("<b>a <i>b</i></b> c", "*a /b/* c"),
            ("<i><b>a</b> b</i> c", "/*a* b/ c"),
            ("<b>a <i>b</b> c</i>", "*a b* c"),
            ("<b>a</b> <b>b</b>", "*a* *b*"),
            ("<b>a </b><b>b</b>", "*a b*"),
            ("<b>run <code>x <i>y</i></code></b>.", "*run ~x y~*."),
            // Around and across a link, a heading, a list and code.
            ("<b><a href=\"u\">x</a></b> y", "*[[u][x]]* y"),
            ("<a href=\"u\"><b>x</b></a> y", "[[u][*x*]] y"),
            ("<h2><b>Title </b></h2>x", "*Title*\n\nx"),
            ("<b><ul><li>x</li><li>y</li></ul></b>", "- *x*\n- *y*"),
            (
                "<pre>a <b>b</b></pre>",
                "#+begin_example\na b\n#+end_example",
            ),
            ("(<i>x</i>), <i>and/or</i>!", "(/x/), /and/or/!"),
            ("a&#1;b</b>", "ab"),
        ] {
            assert_eq!(to_org(html), org, "{html}");
        }
    }

    #[test]
    fn broken_html_is_still_read() {
        assert_eq!(to_org("a < b and <b>c"), "a < b and *c*");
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
