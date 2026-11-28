//! Scripted walkthroughs (spec S17 R3–R6), in debug builds only:
//! `BLOSSOM_SCRIPT=docs/walkthroughs/todo-with-deadline.txt blossom DIR`.
//! The app plays the script on itself through its own messages, so it
//! needs no system tools and runs anywhere the app runs. Screenshots go to
//! `BLOSSOM_SCRIPT_OUT` (default `target/walkthroughs/<script>/`).
//!
//! One step per line; `#` starts a comment:
//!
//! ```text
//! open "garden.org"              # a file in the sidebar
//! select "Plant the tomatoes"    # a heading of the open file
//! click "Capture"                # a button, by its label
//! template "TODO"                # capture's template
//! type "Buy milk"                # into the open editor or diagram text (\n for Enter)
//! field deadline "+3d"           # tags, scheduled, deadline, search, new-file
//! keyword "DONE"                 # the status picker
//! move-to "inbox.org"            # pick a file in the Move to… picker
//! drag "Plant the tomatoes"      # press on a heading and move: a drag
//! over heading "Seed list"       # or: over file "inbox.org"
//! drop                           # let go (Esc instead cancels)
//! drag 100,80 to 240,160         # on the diagram canvas, in its pixels
//! key ctrl+shift+e               # a key press
//! wait 300ms
//! shot step-2                    # a screenshot
//! expect file inbox.org contains "DEADLINE: <"
//! expect result "Plant the tomatoes"  # among the search results
//! quit
//! ```
//!
//! A heading drag is three steps so a `shot` can show it in flight. A
//! canvas drag goes through the canvas's own press, move and release code,
//! so it draws, selects, moves and snaps as a person's drag would.
//!
//! A step that can't be done stops the run with a screenshot named
//! `failed` and exit code 1. At the end the runner prints how many clicks
//! and key presses the script took, so a change that makes a task longer
//! shows (R6).

use std::path::PathBuf;
use std::time::Duration;

/// One step.
#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    /// Open a file from the sidebar.
    Open(String),
    /// Select a heading of the open file by its title.
    Select(String),
    /// Press a button by its label.
    Click(String),
    /// Choose a capture template by name.
    Template(String),
    /// Type into the open editor.
    Type(String),
    /// Type into a field and apply it.
    Field(String, String),
    /// Choose a status.
    Keyword(String),
    /// Choose a file in the Move to… picker.
    MoveTo(String),
    /// Press on a heading of the open file and move: a drag (S13).
    DragHeading(String),
    /// Move the dragged heading over a target.
    Over(Over),
    /// Let go of the dragged heading.
    Drop,
    /// Drag on the diagram canvas from one point to another, in canvas
    /// pixels from its top left (S15).
    CanvasDrag([f32; 2], [f32; 2]),
    /// Press a key: `ctrl+shift+e`, `escape`, `enter`.
    Key(String),
    /// Wait.
    Wait(Duration),
    /// Take a screenshot.
    Shot(String),
    /// A file (vault-relative) must contain a text, within 3 s.
    Expect(String, String),
    /// A heading with this title must be among the search results, within
    /// 60 s (search by meaning first loads its model and reads the notes).
    ExpectResult(String),
    /// Close the app.
    Quit,
}

/// What a dragged heading is over.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Over {
    /// A file in the sidebar.
    File(String),
    /// A heading of the open file.
    Heading(String),
}

/// A script being played.
#[derive(Clone, Debug)]
pub struct Script {
    /// Its name (the file's stem), for messages.
    pub name: String,
    /// The steps.
    pub steps: Vec<Step>,
    /// The next step.
    pub pos: usize,
    /// Where screenshots go.
    pub out: PathBuf,
    /// Clicks so far (click, select, open, template, keyword, move-to, a
    /// drag; a field counts one).
    pub clicks: u32,
    /// Key presses so far (each typed character, each key).
    pub keys: u32,
    /// Tries of the current `expect` (it retries for up to 3 s).
    pub tries: u32,
    /// The first step was sent (once the folder's files arrived).
    pub started: bool,
    /// A step failed: the next screenshot is the last.
    pub failed: bool,
}

impl Script {
    /// The script named by `BLOSSOM_SCRIPT`, if set.
    ///
    /// # Errors
    ///
    /// The file can't be read, or a line doesn't parse (with its number).
    pub fn from_env() -> Option<Result<Script, String>> {
        // Debug builds only: release builds carry no way to drive the app.
        if !cfg!(debug_assertions) {
            return None;
        }
        let path = PathBuf::from(std::env::var_os("BLOSSOM_SCRIPT")?);
        let name = path
            .file_stem()
            .map_or_else(|| "script".into(), |s| s.to_string_lossy().into_owned());
        let out = std::env::var_os("BLOSSOM_SCRIPT_OUT").map_or_else(
            || PathBuf::from("target/walkthroughs").join(&name),
            PathBuf::from,
        );
        Some(
            std::fs::read_to_string(&path)
                .map_err(|e| format!("{}: {e}", path.display()))
                .and_then(|text| parse(&text))
                .map(|steps| Script {
                    name,
                    steps,
                    pos: 0,
                    out,
                    clicks: 0,
                    keys: 0,
                    tries: 0,
                    started: false,
                    failed: false,
                }),
        )
    }
}

/// The steps of a script.
///
/// # Errors
///
/// The first line that doesn't parse, with its number.
pub fn parse(text: &str) -> Result<Vec<Step>, String> {
    let mut steps = Vec::new();
    for (n, raw) in text.lines().enumerate() {
        let line = strip_comment(raw).trim();
        if line.is_empty() {
            continue;
        }
        let bad = |why: &str| format!("line {}: {why}: {line}", n + 1);
        let (cmd, rest) = line.split_once(' ').unwrap_or((line, ""));
        let args = words(rest).map_err(|e| bad(&e))?;
        let one = || match args.as_slice() {
            [a] => Ok(a.clone()),
            _ => Err(bad("expects one argument")),
        };
        steps.push(match cmd {
            "open" => Step::Open(one()?),
            "select" => Step::Select(one()?),
            "click" => Step::Click(one()?),
            "template" => Step::Template(one()?),
            "type" => Step::Type(one()?.replace("\\n", "\n")),
            "keyword" => Step::Keyword(one()?),
            "move-to" => Step::MoveTo(one()?),
            "key" => Step::Key(one()?),
            "shot" => Step::Shot(one()?),
            "drag" => match args.as_slice() {
                [a, to, b] if to == "to" => match (point(a), point(b)) {
                    (Some(a), Some(b)) => Step::CanvasDrag(a, b),
                    _ => return Err(bad("a point is like 100,80")),
                },
                [title] => Step::DragHeading(title.clone()),
                _ => return Err(bad("expects: drag \"Heading\" or drag X,Y to X,Y")),
            },
            "over" => match args.as_slice() {
                [k, name] if k == "file" => Step::Over(Over::File(name.clone())),
                [k, name] if k == "heading" => Step::Over(Over::Heading(name.clone())),
                _ => return Err(bad("expects: over file NAME or over heading \"TITLE\"")),
            },
            "drop" => Step::Drop,
            "field" => match args.as_slice() {
                [f, v] => Step::Field(f.clone(), v.clone()),
                _ => return Err(bad("expects a field name and a value")),
            },
            "wait" => {
                let a = one()?;
                let ms = a
                    .strip_suffix("ms")
                    .and_then(|v| v.parse().ok())
                    .or_else(|| {
                        a.strip_suffix('s')
                            .and_then(|v| v.parse::<u64>().ok())
                            .map(|s| s * 1000)
                    })
                    .ok_or_else(|| bad("a wait is like 300ms or 2s"))?;
                Step::Wait(Duration::from_millis(ms))
            }
            "expect" => match args.as_slice() {
                [f, file, c, text] if f == "file" && c == "contains" => {
                    Step::Expect(file.clone(), text.clone())
                }
                [r, title] if r == "result" => Step::ExpectResult(title.clone()),
                _ => {
                    return Err(bad(
                        "expects: expect file NAME contains \"TEXT\" or expect result \"TITLE\"",
                    ));
                }
            },
            "quit" => Step::Quit,
            _ => return Err(bad("unknown step")),
        });
    }
    Ok(steps)
}

/// `100,80` as a point.
fn point(s: &str) -> Option<[f32; 2]> {
    let (x, y) = s.split_once(',')?;
    Some([x.trim().parse().ok()?, y.trim().parse().ok()?])
}

/// `line` up to a `#` that isn't inside quotes.
fn strip_comment(line: &str) -> &str {
    let mut quoted = false;
    for (i, c) in line.char_indices() {
        match c {
            '"' => quoted = !quoted,
            '#' if !quoted => return &line[..i],
            _ => {}
        }
    }
    line
}

/// Words, where `"…"` is one word (with `\"` for a quote).
fn words(s: &str) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    let mut chars = s.chars().peekable();
    while let Some(&c) = chars.peek() {
        if c.is_whitespace() {
            chars.next();
        } else if c == '"' {
            chars.next();
            let mut w = String::new();
            loop {
                match chars.next() {
                    Some('\\') if chars.peek() == Some(&'"') => {
                        chars.next();
                        w.push('"');
                    }
                    Some('"') => break,
                    Some(c) => w.push(c),
                    None => return Err("a quote isn't closed".into()),
                }
            }
            out.push(w);
        } else {
            let mut w = String::new();
            while let Some(&c) = chars.peek() {
                if c.is_whitespace() {
                    break;
                }
                w.push(c);
                chars.next();
            }
            out.push(w);
        }
    }
    Ok(out)
}

/// A key press for `spec` (`ctrl+shift+e`, `escape`, `enter`, `tab`,
/// `down`): the key and its modifiers, or `None` for a name it doesn't know.
#[must_use]
pub fn key(spec: &str) -> Option<iced::keyboard::Event> {
    use iced::keyboard::{self, Key, key::Named};
    let mut modifiers = keyboard::Modifiers::empty();
    let mut name = "";
    for part in spec.split('+') {
        match part.trim().to_ascii_lowercase().as_str() {
            "ctrl" | "control" => modifiers |= keyboard::Modifiers::CTRL,
            "shift" => modifiers |= keyboard::Modifiers::SHIFT,
            "alt" => modifiers |= keyboard::Modifiers::ALT,
            "cmd" | "logo" => modifiers |= keyboard::Modifiers::LOGO,
            _ => name = part.trim(),
        }
    }
    let k = match name.to_ascii_lowercase().as_str() {
        "escape" | "esc" => Key::Named(Named::Escape),
        "enter" => Key::Named(Named::Enter),
        "tab" => Key::Named(Named::Tab),
        "down" => Key::Named(Named::ArrowDown),
        "up" => Key::Named(Named::ArrowUp),
        "left" => Key::Named(Named::ArrowLeft),
        "right" => Key::Named(Named::ArrowRight),
        "delete" => Key::Named(Named::Delete),
        "space" => Key::Named(Named::Space),
        c if c.chars().count() == 1 => Key::Character(c.into()),
        _ => return None,
    };
    Some(keyboard::Event::KeyPressed {
        key: k.clone(),
        modified_key: k,
        physical_key: keyboard::key::Physical::Unidentified(
            keyboard::key::NativeCode::Unidentified,
        ),
        location: keyboard::Location::Standard,
        modifiers,
        text: None,
        repeat: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_steps() {
        let s = parse(
            "# add a TODO\nopen \"garden.org\"\nclick \"Move to…\"  # the button\n\
             type \"Buy milk\\nand eggs\"\nfield deadline \"+3d\"\nwait 300ms\nwait 2s\n\
             expect file inbox.org contains \"DEADLINE: <\"\nkey ctrl+shift+e\nquit\n",
        )
        .unwrap();
        assert_eq!(
            s,
            [
                Step::Open("garden.org".into()),
                Step::Click("Move to…".into()),
                Step::Type("Buy milk\nand eggs".into()),
                Step::Field("deadline".into(), "+3d".into()),
                Step::Wait(Duration::from_millis(300)),
                Step::Wait(Duration::from_secs(2)),
                Step::Expect("inbox.org".into(), "DEADLINE: <".into()),
                Step::Key("ctrl+shift+e".into()),
                Step::Quit,
            ]
        );
        assert!(parse("jump \"x\"").unwrap_err().contains("line 1"));
        assert!(parse("click \"x").unwrap_err().contains("quote"));
        assert!(parse("expect inbox.org \"x\"").is_err());
        assert!(key("ctrl+shift+e").is_some() && key("hyper").is_none());
        assert_eq!(
            parse(
                "drag \"Seed list\"\nover file inbox.org\nover heading \"Water\"\ndrop\n\
                 drag 100,80 to 240.5,160\n"
            )
            .unwrap(),
            [
                Step::DragHeading("Seed list".into()),
                Step::Over(Over::File("inbox.org".into())),
                Step::Over(Over::Heading("Water".into())),
                Step::Drop,
                Step::CanvasDrag([100.0, 80.0], [240.5, 160.0]),
            ]
        );
        assert!(parse("drag 100 to 2,3").is_err());
        assert_eq!(
            parse("expect result \"Seed list\"").unwrap(),
            [Step::ExpectResult("Seed list".into())]
        );
        assert!(parse("over \"x\"").is_err());
    }
}
