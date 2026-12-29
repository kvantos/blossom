//! The note editor's formatting buttons, as org markup: `*bold*`,
//! `/italic/`, `_underline_`, `+strike+`, `~code~`, `[[url][link]]`, `- `
//! lists and `- [ ] ` checkboxes, UPPERCASE and lowercase.
//!
//! Wrapping toggles: a selection already wrapped (the markers inside it or
//! just around it) loses them. With nothing selected the pair goes in with
//! the cursor between. The text stays selected afterwards (on one line), so
//! pressing again undoes it. Lists work on the lines the selection
//! touches, the cursor's line without one.

use std::sync::Arc;

use iced::widget::text_editor::{Action, Content, Cursor, Edit, Motion, Position};

/// A formatting button.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    /// `*bold*`
    Bold,
    /// `/italic/`
    Italic,
    /// `_underline_`
    Underline,
    /// `+strike+`
    Strike,
    /// `~code~`
    Code,
    /// `[[url][text]]`
    Link,
    /// `- ` before each line.
    List,
    /// `- [ ] ` before each line.
    Checkbox,
    /// The lines one level in (S26 R3).
    Indent,
    /// The lines one level out.
    Outdent,
    /// UPPERCASE.
    Upper,
    /// lowercase.
    Lower,
}

impl Format {
    /// Every button, in toolbar order.
    pub const ALL: [Format; 12] = [
        Format::Bold,
        Format::Italic,
        Format::Underline,
        Format::Strike,
        Format::Code,
        Format::Link,
        Format::List,
        Format::Checkbox,
        Format::Outdent,
        Format::Indent,
        Format::Upper,
        Format::Lower,
    ];

    /// The name under the button.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Format::Bold => "Bold",
            Format::Italic => "Italic",
            Format::Underline => "Underline",
            Format::Strike => "Strike",
            Format::Code => "Code",
            Format::Link => "Link",
            Format::List => "List",
            Format::Checkbox => "Checklist",
            Format::Indent => "Indent",
            Format::Outdent => "Outdent",
            Format::Upper => "UPPER",
            Format::Lower => "lower",
        }
    }

    /// What the button's hint says.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Format::Bold => "Bold  *text*",
            Format::Italic => "Italic  /text/",
            Format::Underline => "Underline  _text_",
            Format::Strike => "Strikethrough  +text+",
            Format::Code => "Code: ~text~ on one line; several lines become a code block",
            Format::Link => "Link  [[url][text]]",
            Format::List => "List  - item",
            Format::Checkbox => "Checkboxes  - [ ] item",
            Format::Indent => "Move the lines a level in  Tab",
            Format::Outdent => "Move the lines a level out  Shift+Tab",
            Format::Upper => "UPPERCASE",
            Format::Lower => "lowercase",
        }
    }

    fn marker(self) -> Option<char> {
        match self {
            Format::Bold => Some('*'),
            Format::Italic => Some('/'),
            Format::Underline => Some('_'),
            Format::Strike => Some('+'),
            Format::Code => Some('~'),
            _ => None,
        }
    }
}

/// The languages the code block menu offers (S23 R2); any other can be
/// typed after `#+begin_src`.
pub const LANGUAGES: [&str; 24] = [
    "python",
    "sh",
    "bash",
    "rust",
    "sql",
    "json",
    "yaml",
    "toml",
    "js",
    "ts",
    "html",
    "css",
    "c",
    "cpp",
    "go",
    "java",
    "kotlin",
    "swift",
    "ruby",
    "emacs-lisp",
    "lua",
    "dot",
    "org",
    "text",
];

/// The language box's list.
pub fn languages() -> iced::widget::combo_box::State<String> {
    iced::widget::combo_box::State::new(LANGUAGES.map(String::from).to_vec())
}

/// What a new code block starts with, before its language.
const BEGIN: &str = "#+begin_src ";

/// The Code button (S23 R1): `~code~` around a selection inside one line;
/// a selection over several lines, or an empty line, becomes a
/// `#+begin_src language` block (or stops being one). Whether the text
/// changed.
pub fn code(content: &mut Content, language: &str) -> bool {
    let cursor = content.cursor();
    let lines = match bounds(cursor) {
        Some((a, b)) => a.line != b.line,
        None => content
            .line(cursor.position.line)
            .is_some_and(|l| l.text.trim().is_empty()),
    };
    if lines {
        block(content, language)
    } else {
        wrap(content, '~')
    }
}

/// The lines the selection touches (not a last line it only reaches the
/// start of), else the cursor's line, wrapped in `#+begin_src language` …
/// `#+end_src`; lines that already are such a block are unwrapped. The
/// language is selected afterwards, to type over (S23 R1, R2).
pub fn block(content: &mut Content, language: &str) -> bool {
    let cursor = content.cursor();
    let (first, last) = match bounds(cursor) {
        Some((a, b)) if b.line > a.line && b.column == 0 => (a.line, b.line - 1),
        Some((a, b)) => (a.line, b.line),
        None => (cursor.position.line, cursor.position.line),
    };
    let lines: Vec<String> = (first..=last)
        .filter_map(|i| content.line(i).map(|l| l.text.into_owned()))
        .collect();
    let Some(end) = lines.last().map(String::len) else {
        return false;
    };
    let is_begin = |l: &str| l.trim_start().to_lowercase().starts_with("#+begin_src");
    let is_end = |l: &str| l.trim().eq_ignore_ascii_case("#+end_src");
    content.move_to(Cursor {
        position: Position {
            line: last,
            column: end,
        },
        selection: Some(Position {
            line: first,
            column: 0,
        }),
    });
    if lines.len() >= 2 && is_begin(&lines[0]) && is_end(&lines[lines.len() - 1]) {
        paste(content, &lines[1..lines.len() - 1].join("\n"));
        return true;
    }
    paste(
        content,
        &format!("{BEGIN}{language}\n{}\n#+end_src", lines.join("\n")),
    );
    select(content, first, BEGIN.len(), BEGIN.len() + language.len());
    true
}

/// Applies `f` to `content`; whether the text changed.
pub fn apply(content: &mut Content, f: Format) -> bool {
    if let Some(m) = f.marker() {
        return wrap(content, m);
    }
    match f {
        Format::Link => link(content),
        Format::List => lines(content, false),
        Format::Checkbox => lines(content, true),
        Format::Indent => indent(content, true),
        Format::Outdent => indent(content, false),
        Format::Upper => case(content, true),
        Format::Lower => case(content, false),
        _ => false,
    }
}

/// A heading level for the level picker (S14 R4): 0 is plain text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Level(pub usize);

impl Level {
    /// Text, then Heading 1 to 6.
    pub const ALL: [Level; 7] = [
        Level(0),
        Level(1),
        Level(2),
        Level(3),
        Level(4),
        Level(5),
        Level(6),
    ];
}

impl std::fmt::Display for Level {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.0 {
            0 => f.write_str("Text"),
            n => write!(f, "Heading {n}"),
        }
    }
}

/// The level of `line`: its number of leading stars when they make a
/// heading (`** Groceries` is 2), else 0.
#[must_use]
pub fn level_of(line: &str) -> usize {
    let stars = line.len() - line.trim_start_matches('*').len();
    let rest = &line[stars..];
    if stars > 0 && (rest.is_empty() || rest.starts_with([' ', '\t'])) {
        stars
    } else {
        0
    }
}

/// `line` at `level`: `** Groceries` at 1 is `* Groceries`, at 0 the
/// plain line `Groceries`; a plain line gets stars in front.
#[must_use]
pub fn relevel(line: &str, level: usize) -> String {
    let now = level_of(line);
    let text = if now > 0 {
        line[now..].trim_start_matches([' ', '\t'])
    } else {
        line
    };
    if level == 0 {
        text.to_string()
    } else {
        format!("{} {text}", "*".repeat(level))
    }
}

/// The level of the line the cursor is on.
#[must_use]
pub fn cursor_level(content: &Content) -> usize {
    let line = content.cursor().position.line;
    content.line(line).map_or(0, |l| level_of(&l.text))
}

/// Puts the cursor's line at `level`; whether the text changed. The cursor
/// ends at the line's end.
pub fn set_level(content: &mut Content, level: usize) -> bool {
    let line = content.cursor().position.line;
    let Some(old) = content.line(line).map(|l| l.text.into_owned()) else {
        return false;
    };
    let new = relevel(&old, level);
    if new == old {
        return false;
    }
    content.move_to(Cursor {
        position: Position {
            line,
            column: old.len(),
        },
        selection: Some(Position { line, column: 0 }),
    });
    paste(content, &new);
    true
}

/// The selection's start and end, in order.
fn bounds(c: Cursor) -> Option<(Position, Position)> {
    let other = c.selection?;
    let (a, b) = (c.position, other);
    Some(if (a.line, a.column) <= (b.line, b.column) {
        (a, b)
    } else {
        (b, a)
    })
}

fn select(content: &mut Content, line: usize, from: usize, to: usize) {
    content.move_to(Cursor {
        position: Position { line, column: to },
        selection: Some(Position { line, column: from }),
    });
}

fn paste(content: &mut Content, text: &str) {
    content.perform(Action::Edit(Edit::Paste(Arc::new(text.to_string()))));
}

fn wrap(content: &mut Content, m: char) -> bool {
    let cursor = content.cursor();
    let Some((a, b)) = bounds(cursor) else {
        let mut pair = String::new();
        pair.push(m);
        pair.push(m);
        paste(content, &pair);
        content.perform(Action::Move(Motion::Left));
        return true;
    };
    let sel = content.selection().unwrap_or_default();
    if sel.is_empty() {
        return false;
    }
    let one_line = a.line == b.line;
    // Markers just inside the selection.
    if sel.len() >= 2 && sel.starts_with(m) && sel.ends_with(m) {
        let inner = &sel[m.len_utf8()..sel.len() - m.len_utf8()];
        paste(content, inner);
        if one_line {
            select(content, a.line, a.column, a.column + inner.len());
        }
        return true;
    }
    // Markers just around it.
    if one_line {
        let line = content
            .line(a.line)
            .map_or_else(String::new, |l| l.text.into_owned());
        let bytes = line.as_bytes();
        let around = a.column >= 1
            && b.column < bytes.len()
            && char::from(bytes[a.column - 1]) == m
            && char::from(bytes[b.column]) == m;
        if around {
            select(content, a.line, a.column - 1, b.column + 1);
            paste(content, &sel);
            select(content, a.line, a.column - 1, a.column - 1 + sel.len());
            return true;
        }
    }
    paste(content, &format!("{m}{sel}{m}"));
    if one_line {
        select(content, a.line, a.column + 1, a.column + 1 + sel.len());
    }
    true
}

/// Whether `s` reads as a link target rather than words.
fn looks_like_url(s: &str) -> bool {
    !s.contains(char::is_whitespace)
        && (s.contains("://") || s.starts_with("file:") || s.starts_with("mailto:"))
}

fn link(content: &mut Content) -> bool {
    let cursor = content.cursor();
    let sel = content.selection().filter(|s| !s.is_empty());
    let start = bounds(cursor).map_or(cursor.position, |(a, _)| a);
    match sel {
        // Unwrap a link: keep its text, else its target.
        Some(s) if s.starts_with("[[") && s.ends_with("]]") => {
            let inner = &s[2..s.len() - 2];
            let keep = inner.split_once("][").map_or(inner, |(_, text)| text);
            paste(content, keep);
            true
        }
        Some(s) if looks_like_url(&s) => {
            paste(content, &format!("[[{s}]]"));
            true
        }
        sel => {
            const URL: &str = "https://";
            let text = sel.unwrap_or_else(|| "link".to_string());
            let one_line = !text.contains('\n');
            paste(content, &format!("[[{URL}][{text}]]"));
            if one_line {
                // The address is selected, to type over.
                select(
                    content,
                    start.line,
                    start.column + 2,
                    start.column + 2 + URL.len(),
                );
            }
            true
        }
    }
}

/// A line split into indent, list kind and the rest.
#[derive(PartialEq, Eq)]
enum Kind {
    Plain,
    Bullet,
    Check,
}

fn split(line: &str) -> (&str, Kind, &str) {
    let body = line.trim_start();
    let indent = &line[..line.len() - body.len()];
    for b in [
        "- [ ] ", "- [X] ", "- [x] ", "- [-] ", "+ [ ] ", "+ [X] ", "+ [x] ",
    ] {
        if let Some(rest) = body.strip_prefix(b) {
            return (indent, Kind::Check, rest);
        }
    }
    for b in ["- ", "+ "] {
        if let Some(rest) = body.strip_prefix(b) {
            return (indent, Kind::Bullet, rest);
        }
    }
    (indent, Kind::Plain, body)
}

/// `lines` with list (or checkbox) markers toggled.
fn toggle_lines(lines: &[String], checkbox: bool) -> Vec<String> {
    let want = if checkbox { Kind::Check } else { Kind::Bullet };
    let filled: Vec<&String> = lines.iter().filter(|l| !l.trim().is_empty()).collect();
    let all = !filled.is_empty() && filled.iter().all(|l| split(l).1 == want);
    lines
        .iter()
        .map(|l| {
            if l.trim().is_empty() {
                return l.clone();
            }
            let (indent, kind, rest) = split(l);
            if all {
                format!("{indent}{rest}")
            } else if kind == want {
                l.clone()
            } else if checkbox {
                format!("{indent}- [ ] {rest}")
            } else {
                format!("{indent}- {rest}")
            }
        })
        .collect()
}

fn lines(content: &mut Content, checkbox: bool) -> bool {
    let cursor = content.cursor();
    let (a, b) = bounds(cursor).unwrap_or((cursor.position, cursor.position));
    // A selection ending at the start of a line leaves that line alone.
    let last = if b.line > a.line && b.column == 0 {
        b.line - 1
    } else {
        b.line
    };
    let old: Vec<String> = (a.line..=last)
        .map(|n| {
            content
                .line(n)
                .map_or_else(String::new, |l| l.text.into_owned())
        })
        .collect();
    let new = toggle_lines(&old, checkbox);
    if new == old {
        return false;
    }
    let end = old.last().map_or(0, String::len);
    content.move_to(Cursor {
        position: Position {
            line: last,
            column: end,
        },
        selection: Some(Position {
            line: a.line,
            column: 0,
        }),
    });
    paste(content, &new.join("\n"));
    true
}

/// Tab and Shift+Tab (S26 R3): the selected lines one level in (`deeper`)
/// or out; without a selection the cursor's line, a list item with what is
/// nested in it. Whether the text changed.
pub fn indent(content: &mut Content, deeper: bool) -> bool {
    use blossom_core::editing::{indent_lines, item_end};
    let cursor = content.cursor();
    let all: Vec<String> = (0..content.line_count())
        .map(|n| {
            content
                .line(n)
                .map_or_else(String::new, |l| l.text.into_owned())
        })
        .collect();
    let selected = bounds(cursor).filter(|(a, b)| a != b);
    let (first, last) = match selected {
        // A selection ending at the start of a line leaves that line alone.
        Some((a, b)) if b.line > a.line && b.column == 0 => (a.line, b.line - 1),
        Some((a, b)) => (a.line, b.line),
        None => (cursor.position.line, item_end(&all, cursor.position.line)),
    };
    let new = indent_lines(&all, first..last + 1, deeper);
    let Some(old) = all.get(first..=last).filter(|old| **old != new[..]) else {
        return false;
    };
    let end = |lines: &[String]| Position {
        line: last,
        column: lines.last().map_or(0, String::len),
    };
    let start = Position {
        line: first,
        column: 0,
    };
    content.move_to(Cursor {
        position: end(old),
        selection: Some(start),
    });
    paste(content, &new.join("\n"));
    content.move_to(if selected.is_some() {
        Cursor {
            position: end(&new),
            selection: Some(start),
        }
    } else {
        // The cursor stays by the same letter.
        let after = old[0].len().saturating_sub(cursor.position.column);
        Cursor {
            position: Position {
                line: first,
                column: new[0].len().saturating_sub(after),
            },
            selection: None,
        }
    });
    true
}

fn case(content: &mut Content, upper: bool) -> bool {
    let cursor = content.cursor();
    let Some((a, b)) = bounds(cursor) else {
        return false;
    };
    let Some(sel) = content.selection().filter(|s| !s.is_empty()) else {
        return false;
    };
    let new = if upper {
        sel.to_uppercase()
    } else {
        sel.to_lowercase()
    };
    if new == sel {
        return false;
    }
    paste(content, &new);
    if a.line == b.line {
        select(content, a.line, a.column, a.column + new.len());
    }
    true
}

/// The toolbar above the editor; each button sends `Message::Format`, the
/// level picker `Message::HeadingLevel` (`level` is the cursor line's),
/// the code block language box `Message::CodeBlock` (S23 R2; `languages`
/// is its list, `language` the last one used).
pub fn toolbar<'a>(
    level: usize,
    languages: &'a iced::widget::combo_box::State<String>,
    language: Option<&'a String>,
    picture: bool,
) -> iced::Element<'a, crate::app::Message> {
    use iced::widget::{container, row, text, tooltip};
    use iced::{Font, font};

    use crate::app::Message;
    use crate::icons;

    let letter = |s: &'static str, font: Font| -> iced::Element<'a, Message> {
        text(s).size(16).font(font).center().into()
    };
    let bold = Font {
        weight: font::Weight::Bold,
        ..Font::DEFAULT
    };
    let italic = Font {
        style: font::Style::Italic,
        ..Font::DEFAULT
    };
    let buttons = Format::ALL.map(|f| {
        let face: iced::Element<'a, Message> = match f {
            Format::Bold => letter("B", bold),
            Format::Italic => letter("I", italic),
            Format::Underline => letter("U", Font::DEFAULT),
            Format::Strike => letter("S", Font::DEFAULT),
            Format::Code => icons::view(&icons::CODE, crate::app::ACTION_ICON, false),
            Format::Link => icons::view(&icons::LINK, crate::app::ACTION_ICON, false),
            Format::List => icons::view(&icons::LIST, crate::app::ACTION_ICON, false),
            Format::Checkbox => icons::view(&icons::CHECKBOX, crate::app::ACTION_ICON, false),
            Format::Indent => icons::view(&icons::INDENT, crate::app::ACTION_ICON, false),
            Format::Outdent => icons::view(&icons::OUTDENT, crate::app::ACTION_ICON, false),
            Format::Upper => letter("AB", Font::DEFAULT),
            Format::Lower => letter("ab", Font::DEFAULT),
        };
        crate::app::action_button(
            container(face)
                .center_x(iced::Fill)
                .center_y(crate::app::ACTION_ICON)
                .into(),
            f.label(),
            f.name().to_string(),
            Some(Message::Format(f)),
            false,
        )
    });
    // Not in capture: its entry isn't in a file yet that could hold one.
    let picture = picture.then(|| {
        crate::app::icon_action(
            &icons::PICTURE,
            "Picture…",
            crate::app::PICTURE_HINT.into(),
            Some(Message::InsertPicture),
        )
    });
    let picker = tooltip(
        iced::widget::pick_list(Level::ALL, Some(Level(level)), Message::HeadingLevel)
            .text_size(13)
            .padding([2, 6]),
        container(
            text("The line's heading level: Heading 1 is *, Heading 2 is **; Text is a plain line")
                .size(12),
        )
        .padding([3, 8])
        .style(crate::style::modal),
        tooltip::Position::Bottom,
    )
    .delay(std::time::Duration::from_millis(500));
    let blocks = tooltip(
        iced::widget::combo_box(languages, "Code block…", language, Message::CodeBlock)
            .size(13)
            .padding([2, 6])
            .width(130),
        container(
            text("Put the lines in a code block for a language: type to find one, Enter takes it")
                .size(12),
        )
        .padding([3, 8])
        .style(crate::style::modal),
        tooltip::Position::Bottom,
    )
    .delay(std::time::Duration::from_millis(500));
    row![picker]
        .extend(buttons)
        .push(blocks)
        .push(picture)
        .spacing(2)
        .align_y(iced::Center)
        .wrap()
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `text` with `from..to` (byte columns on line 0) selected.
    fn with(text: &str, from: usize, to: usize) -> Content {
        let mut c = Content::with_text(text);
        select(&mut c, 0, from, to);
        c
    }

    fn run(text: &str, from: usize, to: usize, f: Format) -> (String, Option<String>) {
        let mut c = with(text, from, to);
        apply(&mut c, f);
        (c.text(), c.selection())
    }

    #[test]
    fn code_is_inline_on_one_line_and_a_block_over_several() {
        // S23 R1.
        let mut c = with("a b c", 2, 3);
        assert!(code(&mut c, "python"));
        assert_eq!(c.text(), "a ~b~ c");
        // Two lines: a block, the language selected.
        let mut c = Content::with_text("x = 1\ny = 2\nrest");
        c.move_to(Cursor {
            position: Position { line: 1, column: 5 },
            selection: Some(Position { line: 0, column: 2 }),
        });
        assert!(code(&mut c, "python"));
        assert_eq!(
            c.text(),
            "#+begin_src python\nx = 1\ny = 2\n#+end_src\nrest"
        );
        assert_eq!(c.selection().as_deref(), Some("python"));
        // Pressing it on the block takes it away.
        c.move_to(Cursor {
            position: Position { line: 3, column: 9 },
            selection: Some(Position { line: 0, column: 0 }),
        });
        assert!(code(&mut c, "python"));
        assert_eq!(c.text(), "x = 1\ny = 2\nrest");
        // An empty line: an empty block for the language.
        let mut c = Content::with_text("a\n\nb");
        c.move_to(Cursor {
            position: Position { line: 1, column: 0 },
            selection: None,
        });
        assert!(block(&mut c, "sql"));
        assert_eq!(c.text(), "a\n#+begin_src sql\n\n#+end_src\nb");
        // A selection reaching only the start of a line leaves it out.
        let mut c = Content::with_text("one\ntwo\nthree");
        c.move_to(Cursor {
            position: Position { line: 2, column: 0 },
            selection: Some(Position { line: 0, column: 0 }),
        });
        assert!(block(&mut c, ""));
        assert_eq!(c.text(), "#+begin_src \none\ntwo\n#+end_src\nthree");
    }

    #[test]
    fn wrapping_toggles() {
        // "make it bold": select "it".
        let (t, sel) = run("make it bold", 5, 7, Format::Bold);
        assert_eq!(t, "make *it* bold");
        assert_eq!(sel.as_deref(), Some("it"));
        // Again: the markers around it go.
        let mut c = with("make *it* bold", 6, 8);
        apply(&mut c, Format::Bold);
        assert_eq!(c.text(), "make it bold");
        assert_eq!(c.selection().as_deref(), Some("it"));
        // Markers inside the selection go too.
        assert_eq!(run("a /b/ c", 2, 5, Format::Italic).0, "a b c");
        assert_eq!(run("a b c", 2, 3, Format::Underline).0, "a _b_ c");
        assert_eq!(run("a b c", 2, 3, Format::Strike).0, "a +b+ c");
        assert_eq!(run("a b c", 2, 3, Format::Code).0, "a ~b~ c");
        // Nothing selected: the pair, the cursor between.
        let mut c = Content::with_text("ab");
        c.move_to(Cursor {
            position: Position { line: 0, column: 1 },
            selection: None,
        });
        apply(&mut c, Format::Bold);
        c.perform(Action::Edit(Edit::Insert('x')));
        assert_eq!(c.text(), "a*x*b");
    }

    #[test]
    fn heading_levels() {
        // S14 R4.
        assert_eq!(level_of("** Groceries"), 2);
        assert_eq!(level_of("*bold* text"), 0);
        assert_eq!(level_of("Groceries"), 0);
        assert_eq!(level_of("*"), 1);
        assert_eq!(relevel("** Groceries", 1), "* Groceries");
        assert_eq!(relevel("** Groceries", 0), "Groceries");
        assert_eq!(relevel("Groceries", 3), "*** Groceries");
        assert_eq!(relevel("*bold* text", 1), "* *bold* text");
        assert_eq!(relevel("* TODO Buy :x:", 2), "** TODO Buy :x:");
        let mut c = Content::with_text("intro\n** Groceries\nmilk");
        c.move_to(Cursor {
            position: Position { line: 1, column: 4 },
            selection: None,
        });
        assert_eq!(cursor_level(&c), 2);
        assert!(set_level(&mut c, 1));
        assert_eq!(c.text(), "intro\n* Groceries\nmilk");
        assert!(!set_level(&mut c, 1), "no change");
        assert!(set_level(&mut c, 0));
        assert_eq!(c.text(), "intro\nGroceries\nmilk");
    }

    #[test]
    fn links() {
        let (t, sel) = run("see docs here", 4, 8, Format::Link);
        assert_eq!(t, "see [[https://][docs]] here");
        assert_eq!(sel.as_deref(), Some("https://"));
        assert_eq!(
            run("go https://x.org now", 3, 16, Format::Link).0,
            "go [[https://x.org]] now"
        );
        assert_eq!(run("[[u][docs]]", 0, 11, Format::Link).0, "docs");
        assert_eq!(run("[[u]]", 0, 5, Format::Link).0, "u");
    }

    #[test]
    fn lists_and_checkboxes_toggle() {
        let s = |v: &[&str]| v.iter().map(|l| (*l).to_string()).collect::<Vec<_>>();
        assert_eq!(
            toggle_lines(&s(&["milk", "", "  eggs"]), false),
            s(&["- milk", "", "  - eggs"])
        );
        assert_eq!(
            toggle_lines(&s(&["- milk", "- eggs"]), false),
            s(&["milk", "eggs"])
        );
        assert_eq!(
            toggle_lines(&s(&["- milk", "eggs"]), true),
            s(&["- [ ] milk", "- [ ] eggs"])
        );
        assert_eq!(
            toggle_lines(&s(&["- [X] milk", "- [ ] eggs"]), true),
            s(&["milk", "eggs"])
        );
        // In the editor: two lines selected.
        let mut c = Content::with_text("milk\neggs\nbread");
        c.move_to(Cursor {
            position: Position { line: 1, column: 2 },
            selection: Some(Position { line: 0, column: 1 }),
        });
        apply(&mut c, Format::Checkbox);
        assert_eq!(c.text(), "- [ ] milk\n- [ ] eggs\nbread");
        // No selection: the cursor's line.
        let mut c = Content::with_text("a\nb");
        c.move_to(Cursor {
            position: Position { line: 1, column: 0 },
            selection: None,
        });
        apply(&mut c, Format::List);
        assert_eq!(c.text(), "a\n- b");
    }

    #[test]
    fn tab_moves_lines_and_keeps_the_place() {
        // S26 R3: the selection stays on the lines, the cursor by its letter.
        let mut c = Content::with_text("1. one\n- a\n- b\n");
        c.move_to(Cursor {
            position: Position { line: 3, column: 0 },
            selection: Some(Position { line: 1, column: 0 }),
        });
        assert!(indent(&mut c, true));
        assert_eq!(c.text().trim_end(), "1. one\n   - a\n   - b");
        assert!(indent(&mut c, false));
        assert_eq!(c.text().trim_end(), "1. one\n- a\n- b");
        assert!(!indent(&mut c, false));
        // No selection: the item goes with what is nested in it.
        let mut c = Content::with_text("- x\n- a\n  - b\n- c\n");
        c.move_to(Cursor {
            position: Position { line: 1, column: 3 },
            selection: None,
        });
        assert!(indent(&mut c, true));
        assert_eq!(c.text().trim_end(), "- x\n  - a\n    - b\n- c");
        assert_eq!(c.cursor().position, Position { line: 1, column: 5 });
        // A heading stays.
        let mut c = Content::with_text("* Head\n");
        assert!(!indent(&mut c, true));
    }

    #[test]
    fn case() {
        let (t, sel) = run("say hello", 4, 9, Format::Upper);
        assert_eq!((t.as_str(), sel.as_deref()), ("say HELLO", Some("HELLO")));
        assert_eq!(run("SAY Привет", 0, 16, Format::Lower).0, "say привет");
        // Nothing selected: nothing happens.
        let mut c = Content::with_text("x");
        assert!(!apply(&mut c, Format::Upper));
    }
}
