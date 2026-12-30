//! Bold, italic and code from HTML, written so that Org reads them (S20
//! R1a).
//!
//! HTML puts `<b>` anywhere; Org wants its marker against a word: no space
//! just inside, and a space, punctuation or the line's end outside. So
//! `<b>From: </b>Anna` can't become `*From: *Anna`. While a line is built,
//! [`Style::open`] and [`Style::close`] stand where the tags were;
//! [`resolve`] then turns the finished line into Org.

/// A style Org has markers for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Style {
    Bold,
    Italic,
    Code,
}

impl Style {
    /// Every style, the outermost first where they start together.
    pub const ALL: [Style; 3] = [Style::Bold, Style::Italic, Style::Code];

    /// Stands for the style's start in a line being built.
    pub fn open(self) -> char {
        ['\u{1}', '\u{2}', '\u{3}'][self as usize]
    }

    /// Stands for its end.
    pub fn close(self) -> char {
        ['\u{4}', '\u{5}', '\u{6}'][self as usize]
    }

    fn marker(self) -> char {
        ['*', '/', '~'][self as usize]
    }

    fn bit(self) -> u8 {
        1 << self as u8
    }
}

/// Whether `c` is one of the stand-ins, which an email's own text never
/// keeps.
pub fn is_mark(c: char) -> bool {
    ('\u{1}'..='\u{6}').contains(&c)
}

/// How many more times `style` starts in `line` than it ends.
pub fn net(line: &str, style: Style) -> isize {
    line.chars().fold(0, |n, c| {
        n + isize::from(c == style.open()) - isize::from(c == style.close())
    })
}

/// A character and the styles it has, as [`Style::bit`]s.
type Styled = (char, u8);

/// `line` with Org's markers for the stand-ins, and without spaces at its
/// ends. Where Org has no way to write a style (part of a word), the text
/// stays and the style goes.
pub fn resolve(line: &str) -> String {
    if !line.contains(is_mark) {
        return line.trim().to_string();
    }
    let mut chars = styled(line);
    for style in Style::ALL {
        chars = writable(&chars, style);
    }
    write(&chars)
}

/// The line's characters with their styles; single spaces, which have a
/// style only between two characters that have it.
fn styled(line: &str) -> Vec<Styled> {
    let mut depth = [0usize; 3];
    let mut chars: Vec<Styled> = Vec::with_capacity(line.len());
    for c in line.chars() {
        if let Some(s) = Style::ALL.into_iter().find(|s| s.open() == c) {
            depth[s as usize] += 1;
        } else if let Some(s) = Style::ALL.into_iter().find(|s| s.close() == c) {
            depth[s as usize] = depth[s as usize].saturating_sub(1);
        } else if c != ' ' || chars.last().is_some_and(|l| l.0 != ' ') {
            let bits = Style::ALL
                .into_iter()
                .filter(|s| depth[*s as usize] > 0)
                .fold(0, |b, s| b | s.bit());
            chars.push((c, bits));
        }
    }
    if chars.last().is_some_and(|l| l.0 == ' ') {
        chars.pop();
    }
    for i in 1..chars.len().saturating_sub(1) {
        if chars[i].0 == ' ' {
            chars[i].1 &= chars[i - 1].1 & chars[i + 1].1;
        }
    }
    // Org reads no markers inside code: it is bold as a whole or not.
    let code = Style::Code.bit();
    for i in 1..chars.len() {
        if chars[i].1 & chars[i - 1].1 & code != 0 {
            chars[i].1 = chars[i - 1].1;
        }
    }
    chars
}

/// `chars` with `style` only where Org can write it, adding the space that
/// is missing after a label (`<b>From:</b>Anna`).
fn writable(chars: &[Styled], style: Style) -> Vec<Styled> {
    let bit = style.bit();
    let mut out: Vec<Styled> = Vec::with_capacity(chars.len());
    let mut i = 0;
    while i < chars.len() {
        let has = chars[i].1 & bit != 0;
        let end = chars[i..]
            .iter()
            .position(|c| (c.1 & bit != 0) != has)
            .map_or(chars.len(), |n| i + n);
        let run = &chars[i..end];
        if !has {
            out.extend_from_slice(run);
            i = end;
            continue;
        }
        let next = chars.get(end).copied();
        let before = match out.last() {
            Some(p) if !" \t-({\"".contains(p.0) => label_ends(&out, run[0].0),
            _ => Some(false),
        };
        let after = match next {
            Some(n) if !" \t-.,;:!?')}[".contains(n.0) => label_ends(run, n.0),
            _ => Some(false),
        };
        if let (Some(before), Some(after)) = (before, after)
            && !overlaps(chars, i, end, style)
        {
            if before {
                let bits = out.last().map_or(0, |p| p.1) & run[0].1;
                out.push((' ', bits & !bit));
            }
            out.extend_from_slice(run);
            if let Some(n) = next.filter(|_| after) {
                out.push((' ', run[run.len() - 1].1 & n.1));
            }
        } else {
            out.extend(run.iter().map(|c| (c.0, c.1 & !bit)));
        }
        i = end;
    }
    out
}

/// Between `text` and `next`, which touch: `Some(true)` when `text` ends
/// like a label or a sentence, so a space belongs there. `None` inside a
/// word, a time (`12:30`) and the like, where one would change the text.
fn label_ends(text: &[Styled], next: char) -> Option<bool> {
    let (last, rest) = text.split_last()?;
    let number = next.is_ascii_digit() && rest.last().is_some_and(|c| c.0.is_ascii_digit());
    (":;,!?".contains(last.0) && next.is_alphanumeric() && !number).then_some(true)
}

/// Whether the run `i..end` of `style` starts inside a run of an outer
/// style and ends outside it, or the other way round.
fn overlaps(chars: &[Styled], i: usize, end: usize, style: Style) -> bool {
    Style::ALL
        .into_iter()
        .take_while(|s| *s != style)
        .any(|outer| {
            let has = |k: usize| chars[k].1 & outer.bit() != 0;
            let all = || (i..end).all(has);
            (i > 0 && has(i - 1) && has(i) && !all())
                || (end < chars.len() && has(end) && has(end - 1) && !all())
        })
}

/// Writes the markers where the styles change.
fn write(chars: &[Styled]) -> String {
    let mut out = String::with_capacity(chars.len() + 8);
    let mut open: Vec<Style> = Vec::new();
    // How far each style goes on from here, found once a run.
    let run = |i: usize, s: Style| chars[i..].iter().take_while(|c| c.1 & s.bit() != 0).count();
    for (i, &(c, bits)) in chars.iter().enumerate() {
        while open.iter().any(|s| bits & s.bit() == 0) {
            out.extend(open.pop().map(Style::marker));
        }
        let mut new: Vec<Style> = Style::ALL
            .into_iter()
            .filter(|s| bits & s.bit() != 0 && !open.contains(s))
            .collect();
        // The longest outermost, so that they close in order.
        if new.len() > 1 {
            new.sort_by_key(|s| std::cmp::Reverse(run(i, *s)));
        }
        for s in new {
            out.push(s.marker());
            open.push(s);
        }
        out.push(c);
    }
    out.extend(open.into_iter().rev().map(Style::marker));
    out
}

/// A line of a plain text email that starts with a bold label, as Gmail
/// writes it (`*From: *Anna`), with the marker where Org wants it
/// (`*From:* Anna`). Any other line is `None`.
pub fn label_line(line: &str) -> Option<String> {
    let start = line.find(|c| c != '>' && c != ' ')?;
    let (quote, rest) = line.split_at(start);
    let (label, value) = rest.strip_prefix('*')?.split_once('*')?;
    let name = label.trim_end();
    let moved = name.len() < label.len() || value.starts_with(char::is_alphanumeric);
    if !moved || !name.ends_with(':') || name.starts_with(char::is_whitespace) {
        return None;
    }
    Some(
        format!("{quote}*{name}* {}", value.trim_start())
            .trim_end()
            .to_string(),
    )
}
