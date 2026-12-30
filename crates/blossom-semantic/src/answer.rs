//! Answering a question from the notes (S35 R2 to R5): the closest parts
//! go to a language model, which must quote what its answer rests on and
//! say whether that answers the question at all.

use std::fmt::Write as _;

use blossom_index::Note;

use crate::chat::{Chat, Request};
use crate::rank::{holds_all, subject, words};
use crate::{Passage, SemanticError};

/// How many parts the model reads.
pub const PASSAGES: usize = 6;

/// At most this many tokens are written.
const MOST: usize = 400;

const SYSTEM: &str = "You answer questions from a person's own notes. You use only the notes \
                      given, never what you know yourself. You answer briefly and only in the \
                      form asked for.";

/// The form asked for. Saying whether the quote answers the question
/// before answering is what makes a small model admit that it doesn't:
/// it refused 8 of 8 questions the notes don't answer, against 1 of 8 when
/// it was only told that it may (S35).
const GRAMMAR: &str = r#"root ::= "Quote: " line "\nNote: " [1-9] "\nAnswers the question: " ("no" | "yes\nAnswer: " line)
line ::= [^\n]{1,500}
"#;

/// How the prompt has a missing answer said, in lower case.
const NO: &str = "the notes don't say";

/// An answer, or that there is none.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Answer {
    /// One or two sentences; empty when the notes don't say.
    pub text: String,
    /// The words of the note it rests on, or the closest to an answer when
    /// the notes don't say; only when they really are there.
    pub quote: Option<String>,
    /// Which of the passages it comes from.
    pub source: Option<usize>,
}

/// The message asking `question` of `passages`.
fn prompt(question: &str, passages: &[Passage]) -> String {
    let mut out = String::new();
    for (i, p) in passages.iter().enumerate() {
        let _ = write!(out, "<note number=\"{}\">\n{}\n</note>\n\n", i + 1, p.text);
    }
    out + &format!(
        "Question: {}\n\nAnswer the question from the notes above. Answer in exactly this \
         form:\nQuote: <the words of a note closest to the answer, copied exactly>\n\
         Note: <the number of that note>\n\
         Answers the question: <yes, or no when the quote is about another person, thing or \
         subject, or doesn't say what is asked>\n\
         Answer: <one or two short sentences in the language of the question; \
         \"The notes don't say\" after a no>",
        question.trim()
    )
}

/// Asks `by` the `question` about `passages` (the closest first, at most
/// [`PASSAGES`] are used). `written` gets the answer's own words as they
/// come.
///
/// # Errors
///
/// When it can't be asked, fails, or `stop` says so.
pub fn answer(
    by: &dyn Chat,
    question: &str,
    passages: &[Passage],
    written: &mut dyn FnMut(&str),
    stop: &dyn Fn() -> bool,
) -> Result<Answer, SemanticError> {
    let passages = &passages[..passages.len().min(PASSAGES)];
    if passages.is_empty() {
        return Ok(Answer::default());
    }
    let said = by.chat(
        &Request {
            system: SYSTEM,
            user: &prompt(question, passages),
            grammar: GRAMMAR,
            most: MOST,
        },
        &mut |all| {
            if let Some(a) = part(all, "answer") {
                written(a);
            }
        },
        stop,
    )?;
    Ok(read(&said, passages))
}

/// What follows `label:` in `said`, to the end of its line.
fn part<'a>(said: &'a str, label: &str) -> Option<&'a str> {
    said.lines().find_map(|l| {
        let l = l.trim();
        let (name, rest) = l.split_once(':')?;
        (name.trim_matches(['*', ' ']).eq_ignore_ascii_case(label))
            .then(|| rest.trim_matches(['*', ' ']))
    })
}

/// Reads what the model said.
fn read(said: &str, passages: &[Passage]) -> Answer {
    let yes =
        part(said, "answers the question").is_some_and(|a| a.to_lowercase().starts_with("yes"));
    // SmolLM3 says yes now and then, and then that the notes don't say.
    let text = part(said, "answer")
        .filter(|a| yes && !a.to_lowercase().replace('’', "'").starts_with(NO))
        .unwrap_or_default();
    let named = part(said, "note")
        .and_then(|n| n.trim_start_matches('#').parse::<usize>().ok())
        .and_then(|n| n.checked_sub(1))
        .filter(|n| *n < passages.len());
    let quote = part(said, "quote")
        .unwrap_or_default()
        .trim_matches(['"', '“', '”', '«', '»', '<', '>', ' ']);
    // Models name the wrong note now and then: the one with the words is
    // right.
    let place = named
        .into_iter()
        .chain(0..passages.len())
        .find(|i| says(&passages[*i].text, quote));
    Answer {
        text: text.to_string(),
        quote: place.map(|_| quote.to_string()),
        source: place.or(named.filter(|_| !text.is_empty())),
    }
}

/// Whether `text` has the words of `quote`, in order; spaces, marks and
/// case don't count.
fn says(text: &str, quote: &str) -> bool {
    let join = |s: &str| format!(" {} ", words(s).collect::<Vec<_>>().join(" "));
    let quote = join(quote);
    quote.len() > 2 && join(text).contains(&quote)
}

/// Something still to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Open {
    /// Which of the notes.
    pub index: usize,
    /// The unchecked box's text; `None` for the task itself.
    pub item: Option<String>,
}

/// Ways to ask what is left.
const LEFT: &[&str] = &[
    "is left",
    "what's left",
    "what’s left",
    "left to do",
    "still to do",
    "still open",
    "to be done",
    "open tasks",
    "remaining",
    "remains",
    "not done",
    "unfinished",
    "что осталось",
    "осталось сделать",
    "что еще",
    "что ещё",
    "не сделано",
];

/// Words of such a question that don't name its subject, beside those that
/// never do.
const ASKING: &[&str] = &[
    "open",
    "remains",
    "unfinished",
    "item",
    "items",
    "сделать",
    "сделано",
    "ещё",
];

/// For "what is left for X": the open tasks and unchecked boxes of the
/// notes about X and what is under them, from the notes' own marks, not
/// from a model (S35 R5). `None` when it asks something else, names no
/// subject, or no note is about it.
#[must_use]
pub fn open_tasks(question: &str, notes: &[Note]) -> Option<Vec<Open>> {
    let lower = question.to_lowercase();
    if !LEFT.iter().any(|l| lower.contains(l)) {
        return None;
    }
    let mut about_what = subject(question);
    about_what.retain(|w| !ASKING.contains(&w.as_str()));
    if about_what.is_empty() {
        return None;
    }
    let mut about = false;
    let mut out = Vec::new();
    for (index, n) in notes.iter().enumerate() {
        let r = &n.record;
        let place = format!("{} {} {}", r.path, r.parents.join(" "), r.title);
        if !holds_all(&place, &about_what) {
            continue;
        }
        about = true;
        if r.done {
            continue;
        }
        if r.keyword.is_some() {
            out.push(Open { index, item: None });
        }
        for l in r.text.lines().skip(1) {
            let l = l.trim_start();
            let Some((bullet, rest)) = l.split_once(' ') else {
                continue;
            };
            let bullet = matches!(bullet, "-" | "+" | "*")
                || bullet
                    .strip_suffix(['.', ')'])
                    .is_some_and(|n| n.parse::<u32>().is_ok());
            let rest = rest.trim_start();
            if bullet
                && let Some(t) = rest
                    .strip_prefix("[ ]")
                    .or_else(|| rest.strip_prefix("[-]"))
                && !t.trim().is_empty()
            {
                out.push(Open {
                    index,
                    item: Some(t.trim().to_string()),
                });
            }
        }
    }
    about.then_some(out)
}

#[cfg(test)]
mod tests {
    use blossom_core::{Document, Keywords};
    use blossom_index::records;

    use super::*;
    use crate::Hit;

    fn passages(texts: &[&str]) -> Vec<Passage> {
        texts
            .iter()
            .enumerate()
            .map(|(index, t)| Passage {
                hit: Hit {
                    index,
                    score: 0.0,
                    part: 0,
                },
                text: (*t).to_string(),
            })
            .collect()
    }

    /// Says the same whatever it is asked.
    struct Says(&'static str);

    impl Chat for Says {
        fn chat(
            &self,
            request: &Request<'_>,
            written: &mut dyn FnMut(&str),
            _: &dyn Fn() -> bool,
        ) -> Result<String, SemanticError> {
            assert!(request.user.contains("<note number=\"1\">"));
            for (i, _) in self.0.char_indices() {
                written(&self.0[..i]);
            }
            Ok(self.0.to_string())
        }
    }

    fn ask(says: &'static str, p: &[Passage]) -> (Answer, Option<String>) {
        let mut last = None;
        let a = answer(
            &Says(says),
            "Which columns?",
            p,
            &mut |t| last = Some(t.to_string()),
            &|| false,
        )
        .unwrap();
        (a, last)
    }

    #[test]
    fn an_answer_with_its_quote() {
        // S35 R3.
        let p = passages(&["Tea\nGreen.", "Table\nThe columns:  source, *target*."]);
        let said = "Quote: \"the columns: source, target\"\nNote: 1\n\
                    Answers the question: yes\nAnswer: Source and target.";
        let (a, last) = ask(said, &p);
        assert_eq!(a.text, "Source and target.");
        assert_eq!(a.quote.as_deref(), Some("the columns: source, target"));
        // It named the wrong note.
        assert_eq!(a.source, Some(1));
        assert_eq!(last.as_deref(), Some("Source and target"));
        // Words no note has aren't shown as a quote.
        let said = "Quote: columns are blue\nNote: 2\nAnswers the question: yes\nAnswer: Blue.";
        let (a, _) = ask(said, &p);
        assert_eq!((a.quote, a.source), (None, Some(1)));
    }

    #[test]
    fn the_notes_do_not_say() {
        // S35 R4.
        let p = passages(&["Tea\nGreen."]);
        // It is careful, and says no to words that do answer now and then:
        // they are shown.
        let said = "Quote: Green.\nNote: 1\nAnswers the question: no";
        let closest = Answer {
            text: String::new(),
            quote: Some("Green.".into()),
            source: Some(0),
        };
        assert_eq!(ask(said, &p).0, closest);
        let said = "Quote: Green.\nNote: 1\nAnswers the question: yes\n\
                    Answer: The notes don't say.";
        assert_eq!(ask(said, &p).0, closest);
        let said = "Quote: Black.\nNote: 1\nAnswers the question: no";
        assert_eq!(ask(said, &p).0, Answer::default());
        assert_eq!(ask("Something else entirely", &p).0, Answer::default());
        let none = answer(&Says(""), "x", &[], &mut |_| {}, &|| false).unwrap();
        assert_eq!(none, Answer::default());
    }

    #[test]
    fn what_is_left_comes_from_the_notes() {
        // S35 R5.
        let doc = Document::parse(
            "* Crosswalk\n** TODO Load the 2025 file\n- [ ] ask Tom\n- [X] find it\n\
             ** DONE Agree the columns\n- [ ] forgotten\n** Notes\n1. [ ] archive\n\
             * TODO Buy milk\n",
            Keywords::default(),
        );
        let notes: Vec<Note> = records("work.org", &doc, &Keywords::default(), 0)
            .into_iter()
            .map(Note::from)
            .collect();
        let open = |q: &str| {
            open_tasks(q, &notes).map(|o| {
                o.into_iter()
                    .map(|o| {
                        o.item
                            .unwrap_or_else(|| notes[o.index].record.title.clone())
                    })
                    .collect::<Vec<_>>()
            })
        };
        assert_eq!(
            open("what is left for crosswalk task").unwrap(),
            ["Load the 2025 file", "ask Tom", "archive"]
        );
        assert_eq!(open("What's left for the garden?"), None);
        assert_eq!(
            open("which columns did we agree on for the crosswalk"),
            None
        );
        assert_eq!(open("what is left"), None);
    }
}
