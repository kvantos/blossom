//! Source blocks in the read view (S23 R3, R5, R6): syntax colours from
//! `syntect` (through iced's highlighter), the language at the top right,
//! and a Copy button. Example and fixed-width blocks look the same,
//! without colours.

use std::cell::RefCell;
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;

use iced::highlighter::{Settings, Stream, Theme as Palette};
use iced::widget::text::Span;
use iced::widget::{button, column, container, row, space, text};
use iced::{Color, Element, Fill, Theme};

use crate::read::Ink;
use crate::style;

/// Coloured runs of each line: byte range and colour (`None`: the text's
/// own).
type Runs = Vec<Vec<(Range<usize>, Option<Color>)>>;

/// How many blocks' colours are kept (the read view redraws often).
const KEPT: usize = 128;

thread_local! {
    static CACHE: RefCell<HashMap<(String, String, bool), Rc<Runs>>> =
        RefCell::new(HashMap::new());
}

/// The highlighter's colours for a dark or a light theme.
fn palette(dark: bool) -> Palette {
    if dark {
        Palette::Base16Ocean
    } else {
        Palette::InspiredGitHub
    }
}

/// The name syntect knows a language by, for org's names (`emacs-lisp`,
/// `shell`, `C`); others as written, in lower case.
fn token(language: &str) -> String {
    let lower = language.trim().to_lowercase();
    match lower.as_str() {
        "emacs-lisp" | "elisp" | "common-lisp" | "scheme" => "lisp",
        "shell" | "bash" | "zsh" => "sh",
        "javascript" => "js",
        "typescript" => "ts",
        "c++" => "cpp",
        "python3" => "py",
        "dot" => "dot",
        _ => return lower,
    }
    .to_string()
}

/// `code`'s coloured runs in `language`; plain for a language syntect
/// doesn't know.
fn runs(language: &str, code: &str, dark: bool) -> Rc<Runs> {
    let key = (language.to_string(), code.to_string(), dark);
    if let Some(hit) = CACHE.with(|c| c.borrow().get(&key).cloned()) {
        return hit;
    }
    let mut stream = Stream::new(&Settings {
        theme: palette(dark),
        token: token(language),
    });
    let out: Runs = code
        .split('\n')
        .map(|line| {
            let runs = stream
                .highlight_line(line)
                .map(|(range, h)| (range, h.color()))
                .collect();
            stream.commit();
            runs
        })
        .collect();
    let out = Rc::new(out);
    CACHE.with(|c| {
        let mut c = c.borrow_mut();
        if c.len() >= KEPT {
            c.clear();
        }
        c.insert(key, out.clone());
    });
    out
}

/// The spans of `code`, coloured for `language` (none: plain).
pub fn spans<'a, M: Clone>(language: Option<&str>, code: &'a str, ink: Ink) -> Vec<Span<'a, M>> {
    let size = ink.size.saturating_sub(1);
    let plain = |s: &'a str| Span::new(s).font(ink.code).size(size);
    let cut = |span: Span<'a, M>, s: &'a str| crate::read::larger(span, s, size, ink.cjk);
    let Some(language) = language.filter(|l| !l.is_empty()) else {
        return cut(plain(code), code);
    };
    let runs = runs(language, code, ink.dark);
    let mut out = Vec::new();
    for (n, line) in code.split('\n').enumerate() {
        if n > 0 {
            out.push(plain("\n"));
        }
        let mut at = 0;
        for (range, colour) in runs.get(n).map_or(&[][..], Vec::as_slice) {
            let (Some(piece), true) = (line.get(range.clone()), range.start >= at) else {
                continue;
            };
            if range.start > at {
                out.extend(cut(plain(&line[at..range.start]), &line[at..range.start]));
            }
            let span = plain(piece);
            let span = match colour {
                Some(c) => span.color(*c),
                None => span,
            };
            out.extend(cut(span, piece));
            at = range.end;
        }
        if at < line.len() {
            out.extend(cut(plain(&line[at..]), &line[at..]));
        }
    }
    out
}

/// A code block: the language and Copy at the top right, the code below.
pub fn view<'a, M: Clone + 'a>(
    language: Option<&'a str>,
    code: impl Into<Element<'a, M>>,
    copy: M,
) -> Element<'a, M> {
    let label = language.filter(|l| !l.is_empty()).unwrap_or("");
    let top = row![
        space::horizontal().width(Fill),
        text(label).size(11).style(|t: &Theme| text::Style {
            color: Some(style::dim(t)),
        }),
        button(text("Copy").size(11))
            .on_press(copy)
            .padding([1, 6])
            .style(button::text),
    ]
    .spacing(8)
    .align_y(iced::Center);
    container(column![top, code.into()].spacing(2))
        .padding(iced::Padding::default().top(4).right(8).bottom(10).left(10))
        .width(Fill)
        .style(style::code_block)
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_languages_get_colours_and_others_stay_plain() {
        // S23 R3: a sample in each language gets some colour.
        let coloured = |lang: &str, code: &str| {
            runs(lang, code, false)
                .iter()
                .flatten()
                .any(|(_, c)| c.is_some())
        };
        for (lang, code) in [
            ("rust", "fn main() { let x = 1; }"),
            ("python", "def f(x):\n    return 1"),
            ("sh", "echo \"hi\" | grep h"),
            ("shell", "for f in *; do echo $f; done"),
            ("sql", "SELECT a FROM t WHERE b = 1;"),
            ("json", "{\"a\": 1}"),
            ("yaml", "a: 1"),
            ("js", "const x = () => 1;"),
            ("C", "int main(void) { return 0; }"),
            ("go", "func main() { return }"),
            ("emacs-lisp", "(defun f (x) \"doc\" x)"),
            ("elisp", "(setq a 1)"),
            ("html", "<p class=\"a\">x</p>"),
            ("toml", "[a]\nb = 1"),
        ] {
            assert!(coloured(lang, code), "{lang}");
        }
        let r = runs("rust", "fn main() {\n    let x = 1;\n}", true);
        assert_eq!(r.len(), 3);
        assert!(!coloured("no-such-language", "fn main() { let x = 1; }"));
    }

    #[test]
    fn spans_keep_every_byte_in_order() {
        let ink = Ink {
            link: Color::BLACK,
            date: Color::BLACK,
            body: iced::Font::DEFAULT,
            code: iced::Font::MONOSPACE,
            size: 14,
            cjk: 150,
            dark: false,
        };
        let code = "let s = \"кофе 咖啡\"; // ok\nx";
        for lang in [Some("rust"), Some("nope"), None] {
            let joined: String = spans::<()>(lang, code, ink)
                .iter()
                .map(|s| s.text.as_ref())
                .collect();
            assert_eq!(joined, code, "{lang:?}");
        }
    }
}
