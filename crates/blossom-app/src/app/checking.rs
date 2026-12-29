//! Check in the note's editor (S33): spelling, grammar and style, by
//! `OfflineGloss`.

use std::sync::Arc;

use blossom_semantic::writing::{self, Checker, Finding, Kind, Part, Place, Report};
use iced::widget::text_editor::{Action, Cursor, Edit};
use iced::widget::{Column, button, column, container, row, scrollable, text};
use iced::{Element, Fill, Task};

use super::{App, Message, bold, dim, with_hint};
use crate::file::{Group, SectionEditor};
use crate::settings_panel::{Section, Setting, WritingSetting};
use crate::style;
use crate::writing::{Item, difference, position};

/// What the Check button and the list do.
#[derive(Clone, Debug)]
pub enum Check {
    /// Check spelling and style of the section, or of the selection (R1).
    Start,
    /// Check grammar too, with the language model (R2).
    Grammar,
    /// Stop the check.
    Cancel,
    /// Findings of a check.
    Found(u64, Vec<Finding>),
    /// A check ended.
    Ended(u64, Result<Report, String>),
    /// Select a finding's words (R3).
    Choose(u64),
    /// Put a finding's Nth suggestion in (R4).
    Use(u64, usize),
    /// Put the Nth of its other wordings in (R5).
    UseOther(u64, usize),
    /// Hide a finding until the next check.
    Ignore(u64),
    /// Add its word to the user's own words.
    AddWord(u64),
    /// Whether that worked.
    Added(String, Result<(), String>),
    /// Ask for other wordings.
    Reword(u64),
    /// They came, or not.
    Reworded(u64, Result<(Place, Vec<String>), String>),
    /// Close the list.
    Close,
    /// Open Settings → Writing.
    Settings,
}

fn send(m: Check) -> Message {
    Message::Check(m)
}

/// Runs `work` on a thread of its own; what it says comes as messages.
fn on_thread(
    work: impl FnOnce(&mut dyn FnMut(Check)) + Send + 'static,
) -> Result<Task<Message>, String> {
    let (tx, rx) = iced::futures::channel::mpsc::unbounded();
    std::thread::Builder::new()
        .name("check".into())
        .spawn(move || {
            work(&mut |m| {
                let _ = tx.unbounded_send(m);
            });
        })
        .map_err(|e| e.to_string())?;
    Ok(Task::run(rx, Message::Check))
}

impl App {
    fn section_editor(&mut self) -> Option<&mut SectionEditor> {
        self.file.as_mut()?.editor.as_mut()
    }

    pub(super) fn on_check(&mut self, m: Check) -> Task<Message> {
        if let Check::Settings = m {
            let open = self.update_inner(Message::Setting(Setting::Open));
            let there = self.update_inner(Message::Setting(Setting::Section(Section::Writing)));
            return Task::batch([open, there]);
        }
        if let Check::Added(word, r) = m {
            match r {
                Ok(()) => self.done(format!("Added “{word}” to OfflineGloss's own words")),
                Err(e) => self.say(format!("Couldn't add “{word}”: {e}")),
            }
            return Task::none();
        }
        let Some(ed) = self.section_editor() else {
            return Task::none();
        };
        let w = &mut ed.writing;
        match m {
            Check::Start => return self.start_check(Part::Instant),
            Check::Grammar => return self.start_check(Part::Grammar),
            Check::Cancel => {
                w.cancel();
                w.missing = vec!["The check was stopped".into()];
            }
            Check::Found(id, findings) => w.found(id, findings),
            Check::Ended(id, Ok(r)) => {
                w.ended(id, r.findings, r.missing);
            }
            Check::Ended(id, Err(e)) => {
                if w.ended(id, Vec::new(), vec![format!("Couldn't check: {e}")]) {
                    w.checked = false;
                }
            }
            Check::Choose(id) => {
                w.chosen = Some(id);
                if let Some(at) = w.item(id).and_then(|i| i.at.clone()) {
                    ed.select(&at);
                }
                return iced::widget::operation::focus(super::EDITOR_ID);
            }
            Check::Use(id, n) => {
                let new = w.item(id).and_then(|i| {
                    let new = i.finding.suggestions.get(n)?;
                    Some((i.at.clone()?, new.clone()))
                });
                return self.put_in(new);
            }
            Check::UseOther(id, n) => {
                let new = w.item(id).and_then(|i| {
                    let (at, all) = i.other.as_ref()?;
                    Some((at.clone(), all.get(n)?.clone()))
                });
                return self.put_in(new);
            }
            Check::Ignore(id) => w.ignore(id),
            Check::AddWord(id) => {
                let Some(word) = w.item(id).map(|i| i.words.clone()) else {
                    return Task::none();
                };
                w.known(&word);
                let Ok(checker) = Checker::from_config(&self.config.writing) else {
                    return Task::none();
                };
                let adding = on_thread(move |say| {
                    let r = writing::add_word(&checker, &word);
                    say(Check::Added(word, r));
                });
                return adding.unwrap_or_else(|_| Task::none());
            }
            Check::Reword(id) => return self.reword(id),
            Check::Reworded(id, Ok((place, all))) => {
                if let Err(e) = w.worded(id, &place, all) {
                    self.say(e);
                }
            }
            Check::Reworded(id, Err(e)) => {
                if w.not_worded(id) {
                    self.say(format!("No other wordings: {e}"));
                }
            }
            Check::Close => {
                *w = crate::writing::Writing::default();
                return iced::widget::operation::focus(super::EDITOR_ID);
            }
            Check::Settings | Check::Added(..) => {}
        }
        Task::none()
    }

    /// Checks the selection, else the whole section (R1, R2).
    fn start_check(&mut self, part: Part) -> Task<Message> {
        let checker = Checker::from_config(&self.config.writing);
        let Some(ed) = self.section_editor() else {
            return Task::none();
        };
        let all = ed.content.text();
        let range = ed.selected(&all).unwrap_or(0..all.len());
        let (id, sent, cancel) = ed.writing.start(&all, range, part);
        let work = checker.and_then(|checker| {
            on_thread(move |say| {
                let r = writing::check(&checker, &sent, part, &cancel, &mut |f| {
                    say(Check::Found(id, f));
                });
                say(Check::Ended(id, r));
            })
        });
        match work {
            Ok(task) => Task::batch([task, iced::widget::operation::focus(super::EDITOR_ID)]),
            Err(e) => {
                ed.writing.cancel();
                ed.writing.missing = vec![e];
                Task::none()
            }
        }
    }

    /// Asks for other wordings of finding `id` (R5).
    fn reword(&mut self, id: u64) -> Task<Message> {
        let checker = Checker::from_config(&self.config.writing);
        let Some(ed) = self.section_editor() else {
            return Task::none();
        };
        let problem = ed.writing.item(id).map(|i| i.finding.reason.clone());
        let (Ok(checker), Some(problem)) = (checker, problem) else {
            return Task::none();
        };
        let Some((ask, sent, place, cancel)) = ed.writing.ask(id) else {
            return Task::none();
        };
        let work = on_thread(move |say| {
            let r = writing::wordings(&checker, &sent, &place, &problem, &cancel);
            say(Check::Reworded(ask, r));
        });
        work.unwrap_or_else(|_| Task::none())
    }

    /// Replaces the words at a place, as one undo step (R4).
    fn put_in(&mut self, new: Option<(std::ops::Range<usize>, String)>) -> Task<Message> {
        if let (Some((at, new)), Some(ed)) = (new, self.section_editor()) {
            ed.select(&at);
            self.edit_text(Group::Single, |c, _| {
                c.perform(Action::Edit(Edit::Paste(Arc::new(new))));
                true
            });
        }
        iced::widget::operation::focus(super::EDITOR_ID)
    }

    /// The list of findings beside or under the text (R3).
    pub(super) fn check_list<'a>(&'a self, ed: &'a SectionEditor) -> Element<'a, Message> {
        let w = &ed.writing;
        let small = |label: &'a str, m: Check| {
            button(text(label).size(12))
                .on_press(send(m))
                .padding([2, 8])
                .style(style::outline)
        };
        let status = match w.running() {
            Some(Part::Grammar) => row![
                text("Checking grammar… this can take minutes").size(12),
                small("Stop", Check::Cancel),
            ],
            Some(Part::Instant) => row![text("Checking…").size(12)],
            None => row![
                small("Check again", Check::Start),
                with_hint(
                    small("Check grammar", Check::Grammar),
                    "Reads every sentence with OfflineGloss's language model; it can take minutes",
                ),
            ],
        };
        let mut parts = column![
            row![
                text("Check").size(14).font(bold()).width(Fill),
                status.spacing(8).align_y(iced::Center),
                with_hint(
                    button(text("×").size(14))
                        .on_press(send(Check::Close))
                        .padding([0, 6])
                        .style(button::text),
                    "Close the list and take the marks away",
                ),
            ]
            .spacing(8)
            .align_y(iced::Center),
        ]
        .spacing(6);
        if !w.missing.is_empty() {
            let lines = w.missing.iter();
            let lines = lines.map(|m| text(m).size(12).style(dim).into());
            parts = parts.push(
                row![
                    Column::with_children(lines).spacing(2).width(Fill),
                    small("Settings…", Check::Settings),
                ]
                .spacing(8),
            );
        }
        if w.checked && w.items.is_empty() {
            parts = parts.push(text("Nothing found").size(13));
        }
        let program = self.config.writing.server.is_none();
        let items = w
            .items
            .iter()
            .map(|i| finding_row(i, w, program))
            .collect::<Vec<_>>();
        container(parts.push(scrollable(Column::with_children(items).spacing(4)).height(Fill)))
            .padding(10)
            .width(Fill)
            .height(Fill)
            .style(style::code_block)
            .into()
    }
}

/// `words` on one line, shortened.
fn short(words: &str) -> String {
    let line = words.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() > 60 {
        line.chars().take(57).chain("…".chars()).collect()
    } else {
        line
    }
}

/// A sentence before and after, the changed words marked (R4).
fn sentences<'a>(old: &'a str, new: &'a str) -> Element<'a, Message> {
    use iced::widget::{rich_text, span};
    let (start, was, now, end) = difference(old, new);
    let line = move |words: &'a str, gone: bool| {
        rich_text![
            span::<(), iced::Font>(start),
            span(words).font(bold()).strikethrough(gone),
            span(end),
        ]
        .size(13)
        .width(Fill)
    };
    column![line(was, true), line(now, false)].spacing(2).into()
}

/// One finding. The chosen one also offers what is done less often.
fn finding_row<'a>(
    i: &'a Item,
    w: &'a crate::writing::Writing,
    program: bool,
) -> Element<'a, Message> {
    let kind = i.finding.kind();
    let ink = move |t: &iced::Theme| text::Style {
        color: Some(crate::editor::finding_ink(t, kind)),
    };
    let use_it = |label: String, m: Check| {
        button(text(label).size(13))
            .on_press(send(m))
            .padding([2, 8])
            .style(style::outline)
    };
    let mut head = row![text(i.finding.label()).size(12).style(ink).font(bold())]
        .spacing(8)
        .align_y(iced::Center);
    if kind != Kind::Grammar {
        head = head.push(text(short(&i.words)).size(13));
    }
    let mut body = column![head].spacing(4);
    let suggestions = i.finding.suggestions.iter().enumerate();
    if kind == Kind::Grammar && i.at.is_some() {
        for (n, s) in suggestions {
            body = body.push(sentences(&i.words, s));
            body = body.push(use_it("Correct it".into(), Check::Use(i.id, n)));
        }
    } else if !i.finding.suggestions.is_empty() {
        let all = suggestions.map(|(n, s)| -> Element<'a, Message> {
            if i.at.is_some() {
                use_it(format!("→ {}", short(s)), Check::Use(i.id, n)).into()
            } else {
                text(s).size(13).into()
            }
        });
        body = body.push(row(all).spacing(6).wrap());
    }
    if !i.finding.reason.is_empty() {
        body = body.push(text(&i.finding.reason).size(12).style(dim));
    }
    let chosen = w.chosen == Some(i.id);
    if let (Some((at, all)), true) = (&i.other, chosen) {
        for (n, s) in all.iter().enumerate() {
            body = body.push(sentences(w.words(at), s));
            body = body.push(use_it("Use this".into(), Check::UseOther(i.id, n)));
        }
    }
    if chosen {
        let less = |label, m| {
            button(text(label).size(12))
                .on_press_maybe(m)
                .padding([1, 6])
                .style(button::text)
        };
        let mut more = row![less("Ignore", Some(send(Check::Ignore(i.id))))].spacing(4);
        if kind == Kind::Spelling && program {
            more = more.push(less("Add to dictionary", Some(send(Check::AddWord(i.id)))));
        }
        if kind == Kind::Style && i.at.is_some() {
            more = more.push(if w.asking() == Some(i.id) {
                less("Asking for other wordings…", None)
            } else {
                less("Other wordings", Some(send(Check::Reword(i.id))))
            });
        }
        body = body.push(more);
    }
    button(body.width(Fill))
        .on_press(send(Check::Choose(i.id)))
        .padding([6, 8])
        .width(Fill)
        .style(style::row(chosen))
        .into()
}

impl SectionEditor {
    /// Selects these bytes of its text.
    fn select(&mut self, at: &std::ops::Range<usize>) {
        let all = self.content.text();
        if at.end <= all.len() {
            self.content.move_to(Cursor {
                position: position(&all, at.end),
                selection: Some(position(&all, at.start)),
            });
        }
    }

    /// The bytes selected in its text `all`, if any.
    fn selected(&self, all: &str) -> Option<std::ops::Range<usize>> {
        let c = self.content.cursor();
        let (a, b) = (
            crate::writing::offset(all, c.position),
            crate::writing::offset(all, c.selection?),
        );
        (a != b).then_some(a.min(b)..a.max(b))
    }
}

impl App {
    /// The Writing section's messages (R6).
    pub(super) fn on_writing_setting(&mut self, m: WritingSetting) -> Task<Message> {
        use blossom_vault::config::{self, Secret, edit};
        let Some(p) = &mut self.settings_panel else {
            return Task::none();
        };
        let f = &mut p.writing;
        match m {
            WritingSetting::Program(s) => f.program = s,
            WritingSetting::Server(s) => f.server = s,
            WritingSetting::Token(Secret(s)) => f.token = s,
            WritingSetting::Pick => {
                return Task::perform(
                    async {
                        rfd::AsyncFileDialog::new()
                            .set_title("The offlinegloss program")
                            .pick_file()
                            .await
                            .map(|h| h.path().to_path_buf())
                    },
                    |p| Message::Setting(Setting::Writing(WritingSetting::Picked(p))),
                );
            }
            WritingSetting::Picked(None) => {}
            WritingSetting::Picked(Some(file)) => {
                f.program = config::contract(&file);
                return self.on_writing_setting(WritingSetting::Apply);
            }
            WritingSetting::Apply => {
                let field = |key, value: &str| match value.trim() {
                    "" => edit::Change::unset(Some("writing"), key),
                    v => edit::Change::set(Some("writing"), key, v),
                };
                let changes = [
                    field("program", &f.program),
                    field("server", &f.server),
                    field("token", &f.token),
                ];
                self.write_config(&changes);
                return self.ask_ready();
            }
            WritingSetting::Ready(lines) => f.ready = Some(lines),
        }
        Task::none()
    }

    /// Looks up what is ready for checking, for the panel.
    pub(super) fn ask_ready(&mut self) -> Task<Message> {
        let Some(p) = &mut self.settings_panel else {
            return Task::none();
        };
        p.writing.ready = None;
        let checker = Checker::from_config(&self.config.writing);
        let (done, answer) = iced::futures::channel::oneshot::channel();
        std::thread::spawn(move || {
            let _ = done.send(match checker {
                Ok(c) => writing::ready(&c),
                Err(e) => vec![(false, e)],
            });
        });
        Task::perform(answer, |r| {
            Message::Setting(Setting::Writing(WritingSetting::Ready(
                r.unwrap_or_default(),
            )))
        })
    }
}
