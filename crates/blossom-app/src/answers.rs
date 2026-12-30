//! Answers to questions, above the results of a search by meaning (S35).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use blossom_index::Note;
use blossom_semantic::{Answer, Open, Passage, Summarizer};
use iced::widget::{Column, button, column, container, row, text};
use iced::{Element, Fill};

use crate::app::Message;
use crate::file::Selected;
use crate::style;

/// Open tasks shown at most.
const SHOWN: usize = 12;

/// A place in the notes: a file, and a heading in it or its intro.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    /// The file.
    pub path: String,
    /// What in it.
    pub at: Selected,
    /// The heading's title.
    pub title: String,
}

impl Place {
    fn of(n: &Note) -> Place {
        Place {
            path: n.record.path.clone(),
            at: if n.record.is_intro() {
                Selected::Intro
            } else {
                Selected::Heading(n.record.heading)
            },
            title: n.record.title.clone(),
        }
    }

    fn open(&self) -> Message {
        match self.at {
            Selected::Heading(i) => Message::OpenHeading(self.path.clone(), i),
            _ => Message::OpenIntro(self.path.clone()),
        }
    }
}

/// What an answer to the search can be made from.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Ground {
    /// The words of the search, without its filters.
    pub question: String,
    /// The closest parts of the notes, and where each is.
    pub passages: Vec<(Passage, Place)>,
    /// For "what is left for X": what the notes have open (S35 R5), each
    /// with its unchecked box's text.
    pub left: Option<Vec<(Place, Option<String>)>>,
}

impl Ground {
    /// From what search found among `notes`.
    pub fn new(
        question: &str,
        notes: &[Note],
        passages: Vec<Passage>,
        left: Option<Vec<Open>>,
    ) -> Ground {
        Ground {
            question: question.to_string(),
            passages: passages
                .into_iter()
                .filter_map(|p| notes.get(p.hit.index).map(|n| (p, Place::of(n))))
                .collect(),
            left: left.map(|l| {
                l.into_iter()
                    .filter_map(|o| notes.get(o.index).map(|n| (Place::of(n), o.item)))
                    .collect()
            }),
        }
    }
}

/// How an answer is getting on.
#[derive(Clone, Debug)]
pub enum State {
    /// The model isn't downloaded; the user decides.
    NeedsModel,
    /// Waiting for the model's download.
    Downloading,
    /// Being written.
    Writing,
    /// Written, or why not.
    Done(Result<Answer, String>),
}

/// The answer to one search.
#[derive(Debug)]
pub struct Asked {
    /// Which job writes it.
    pub id: u64,
    /// The search it answers, as typed.
    pub query: String,
    /// What it is made from.
    pub ground: Ground,
    /// Since when it is written.
    pub since: Instant,
    /// Stops it.
    pub cancel: Arc<AtomicBool>,
    /// Its words so far.
    pub written: Arc<Mutex<String>>,
    /// How it is getting on.
    pub state: State,
}

impl Drop for Asked {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

/// The part above the results: open tasks, or the button and the answer.
/// `by` is what writes answers; `None` when that setting can't be used.
pub fn view<'a>(
    ground: &'a Ground,
    asked: Option<&'a Asked>,
    by: Option<&Summarizer>,
    downloading: Option<(u64, u64)>,
) -> Option<Element<'a, Message>> {
    if let Some(left) = &ground.left {
        return Some(left_view(left));
    }
    if let Some(a) = asked {
        return Some(asked_view(a, by, downloading));
    }
    if ground.passages.is_empty() {
        return None;
    }
    Some(
        row![
            button(text("Answer").size(13))
                .on_press(Message::Answer)
                .padding([4, 14])
                .style(button::primary),
            text(match by {
                Some(Summarizer::Server(_)) => "Your server writes a short answer from these notes",
                _ => "Writes a short answer from these notes, on this computer",
            })
            .size(12)
            .style(dim),
        ]
        .spacing(8)
        .align_y(iced::Center)
        .into(),
    )
}

fn dim(theme: &iced::Theme) -> text::Style {
    text::Style {
        color: Some(style::dim(theme)),
    }
}

fn boxed(parts: Vec<Element<'_, Message>>) -> Element<'_, Message> {
    container(Column::with_children(parts).spacing(8))
        .padding(12)
        .width(Fill)
        .style(style::banner)
        .into()
}

fn small(label: &str, on: Message) -> Element<'_, Message> {
    button(text(label).size(12))
        .on_press(on)
        .padding([2, 10])
        .style(style::outline)
        .into()
}

/// A link to `place`.
fn link<'a>(label: String, place: &Place) -> Element<'a, Message> {
    button(text(label).size(13).style(|t: &iced::Theme| text::Style {
        color: Some(style::link(t)),
    }))
    .on_press(place.open())
    .padding(0)
    .style(button::text)
    .into()
}

fn left_view(left: &[(Place, Option<String>)]) -> Element<'_, Message> {
    let mut parts: Vec<Element<'_, Message>> = vec![
        text(match left.len() {
            0 => "Nothing left to do: no open task or unchecked box".to_string(),
            1 => "Still to do: 1 thing".to_string(),
            n => format!("Still to do: {n} things"),
        })
        .size(14)
        .into(),
    ];
    for (place, item) in left.iter().take(SHOWN) {
        let line = match item {
            Some(i) => link(format!("☐ {i}"), place),
            None => link(place.title.clone(), place),
        };
        parts.push(if item.is_some() {
            row![line, text(place.title.as_str()).size(12).style(dim)]
                .spacing(8)
                .align_y(iced::Center)
                .wrap()
                .into()
        } else {
            line
        });
    }
    if left.len() > SHOWN {
        parts.push(
            text(format!("and {} more", left.len() - SHOWN))
                .size(12)
                .style(dim)
                .into(),
        );
    }
    parts.push(
        text("From the notes' own TODO states and checkboxes")
            .size(12)
            .style(dim)
            .into(),
    );
    boxed(parts)
}

fn asked_view<'a>(
    a: &'a Asked,
    by: Option<&Summarizer>,
    downloading: Option<(u64, u64)>,
) -> Element<'a, Message> {
    match &a.state {
        State::NeedsModel => {
            let Some(Summarizer::Builtin(m)) = by else {
                return boxed(vec![
                    text(
                        "Answers are written by the model chosen in Settings → Import, and it is \
                         off or can't be used.",
                    )
                    .size(13)
                    .into(),
                    small("Open Settings", Message::AnswerSettings),
                ]);
            };
            boxed(vec![
                text(format!(
                    "Answers need a language model on this computer: {}, {}.{} GB, downloaded once.",
                    m.display_name(),
                    m.download_mb() / 1000,
                    m.download_mb() % 1000 / 100
                ))
                .size(13)
                .into(),
                row![
                    small("Download", Message::AnswerDownload),
                    small("Choose another", Message::AnswerSettings),
                ]
                .spacing(8)
                .into(),
            ])
        }
        State::Downloading => {
            let (done, total) = downloading.unwrap_or_default();
            boxed(vec![
                text(format!(
                    "Downloading the language model: {done} of {total} MB. The answer follows."
                ))
                .size(13)
                .into(),
            ])
        }
        State::Writing => {
            let so_far = a
                .written
                .lock()
                .map_or_else(|_| String::new(), |w| w.clone());
            let mut parts = Vec::new();
            if !so_far.is_empty() {
                parts.push(text(so_far).size(15).into());
            }
            parts.push(
                row![
                    text(format!(
                        "Reading the closest notes and writing… ({} s)",
                        a.since.elapsed().as_secs()
                    ))
                    .size(12)
                    .style(dim),
                    small("Stop", Message::AnswerStop),
                ]
                .spacing(8)
                .align_y(iced::Center)
                .into(),
            );
            boxed(parts)
        }
        State::Done(Err(e)) => boxed(vec![
            text(format!("No answer: {e}")).size(13).into(),
            small("Try again", Message::Answer),
        ]),
        State::Done(Ok(answer)) => done_view(a, answer),
    }
}

fn done_view<'a>(a: &'a Asked, answer: &'a Answer) -> Element<'a, Message> {
    let said = !answer.text.is_empty();
    let mut parts: Vec<Element<'a, Message>> = vec![
        text(if said {
            answer.text.as_str()
        } else {
            "Your notes don't seem to say"
        })
        .size(15)
        .into(),
    ];
    let note = match (&answer.quote, said) {
        (Some(_), true) => "Written by a small language model from the words quoted",
        (None, true) => {
            "Written by a small language model that didn't quote the note exactly: check it there"
        }
        (Some(_), false) => "The closest words found:",
        (None, false) => "The closest notes are below.",
    };
    let note = text(note).size(12).style(dim);
    let mut from = column![].spacing(4);
    if let Some((_, place)) = answer.source.and_then(|i| a.ground.passages.get(i)) {
        if let Some(q) = &answer.quote {
            from = from.push(text(format!("“{q}”")).size(13).style(dim));
        }
        from = from.push(
            row![
                link(place.title.clone(), place),
                text(place.path.as_str()).size(12).style(dim),
            ]
            .spacing(8)
            .align_y(iced::Center)
            .wrap(),
        );
    }
    if said {
        parts.push(from.into());
        parts.push(note.into());
    } else {
        parts.push(note.into());
        parts.push(from.into());
    }
    boxed(parts)
}
