//! Markdown in diagram text, only inside an explicit block (spec S15 R7):
//! a text whose trimmed form starts with `|md` and ends with `|`, as d2
//! writes it. Anything else is plain text, drawn as typed. Inside the
//! block: `**bold**`, `*italic*`, `` `code` ``, `# heading` lines and `- `
//! bullets. The `.excalidraw` source keeps the text as typed; Blossom draws
//! it formatted on the canvas and in the SVG.

/// A heading line is this much larger than the text.
pub const HEADING: f32 = 1.25;

/// A stretch of text in one style.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Run {
    /// The words.
    pub text: String,
    /// `**bold**` (and headings).
    pub bold: bool,
    /// `*italic*`.
    pub italic: bool,
    /// `` `code` ``, in the monospace font.
    pub code: bool,
}

/// One line of a Markdown block.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    /// Its runs, in order.
    pub runs: Vec<Run>,
    /// A `# heading` line: larger and bold.
    pub heading: bool,
}

/// The lines of `text` when it is a `|md … |` block, else `None`.
#[must_use]
pub fn parse(text: &str) -> Option<Vec<Line>> {
    let body = text.trim().strip_prefix("|md")?.strip_suffix('|')?;
    let body = body.trim_matches(|c: char| c == '\n' || c == '\r' || c == ' ');
    Some(body.lines().map(line).collect())
}

fn line(raw: &str) -> Line {
    let trimmed = raw.trim_start();
    if let Some(h) = trimmed.strip_prefix('#') {
        let title = h.trim_start_matches('#').trim();
        let mut runs = inline(title);
        for r in &mut runs {
            r.bold = true;
        }
        return Line {
            runs,
            heading: true,
        };
    }
    let (bullet, rest) = match trimmed.strip_prefix("- ") {
        Some(rest) => {
            let indent = &raw[..raw.len() - trimmed.len()];
            (Some(format!("{indent}• ")), rest)
        }
        None => (None, raw),
    };
    let mut runs = Vec::new();
    if let Some(b) = bullet {
        runs.push(plain(b));
    }
    runs.extend(inline(rest));
    Line {
        runs,
        heading: false,
    }
}

fn plain(text: String) -> Run {
    Run {
        text,
        bold: false,
        italic: false,
        code: false,
    }
}

/// `**bold**`, `*italic*` and `` `code` `` in one line. Markers toggle;
/// inside code nothing else counts.
fn inline(s: &str) -> Vec<Run> {
    let mut runs: Vec<Run> = Vec::new();
    let (mut bold, mut italic, mut code) = (false, false, false);
    let mut buf = String::new();
    let mut chars = s.chars().peekable();
    let mut flush = |buf: &mut String, bold, italic, code| {
        if !buf.is_empty() {
            runs.push(Run {
                text: std::mem::take(buf),
                bold,
                italic,
                code,
            });
        }
    };
    while let Some(c) = chars.next() {
        match c {
            '`' => {
                flush(&mut buf, bold, italic, code);
                code = !code;
            }
            '*' if !code && chars.peek() == Some(&'*') => {
                chars.next();
                flush(&mut buf, bold, italic, code);
                bold = !bold;
            }
            '*' if !code => {
                flush(&mut buf, bold, italic, code);
                italic = !italic;
            }
            c => buf.push(c),
        }
    }
    flush(&mut buf, bold, italic, code);
    runs
}

/// About how wide `run` is at `size` (the estimate element sizes use, a
/// little wider for bold and monospace).
#[must_use]
pub fn run_width(run: &Run, size: f32) -> f32 {
    let w = crate::excalidraw::text_width(&run.text, size);
    if run.code {
        w * 0.6 / 0.55
    } else if run.bold {
        w * 1.06
    } else {
        w
    }
}

/// The size a line's text is drawn at.
#[must_use]
pub fn line_size(line: &Line, size: f32) -> f32 {
    if line.heading { size * HEADING } else { size }
}

/// About how wide a line is.
#[must_use]
pub fn line_width(line: &Line, size: f32) -> f32 {
    let s = line_size(line, size);
    line.runs.iter().map(|r| run_width(r, s)).sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(text: &str, bold: bool, italic: bool, code: bool) -> Run {
        Run {
            text: text.into(),
            bold,
            italic,
            code,
        }
    }

    #[test]
    fn only_inside_the_block() {
        assert_eq!(parse("**not** markdown"), None);
        assert_eq!(parse("|md no end"), None);
        let lines = parse("|md **Server** handles `/api`|").unwrap();
        assert_eq!(
            lines[0].runs,
            [
                r("Server", true, false, false),
                r(" handles ", false, false, false),
                r("/api", false, false, true),
            ]
        );
    }

    #[test]
    fn headings_bullets_and_italics() {
        let lines = parse("|md\n# Plan\n- *one* thing\n- `a*b`\n|").unwrap();
        assert_eq!(lines.len(), 3);
        assert!(lines[0].heading);
        assert_eq!(lines[0].runs, [r("Plan", true, false, false)]);
        assert_eq!(
            lines[1].runs,
            [
                r("• ", false, false, false),
                r("one", false, true, false),
                r(" thing", false, false, false),
            ]
        );
        assert_eq!(
            lines[2].runs[1],
            r("a*b", false, false, true),
            "no italics in code"
        );
        assert!(line_width(&lines[0], 20.0) > line_width(&parse("|md Plan|").unwrap()[0], 20.0));
    }
}
