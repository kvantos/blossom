//! Putting headings in their place (S28): add one inside another, drop one
//! before, after or inside another, capture under one, and the times
//! behind the "Recently edited" order.

use std::sync::Arc;

use blossom_core::{Document, InsertAt, NewHeading};
use blossom_vault::Revision;
use blossom_vault::ops::HeadingRef;
use iced::widget::{button, mouse_area, row, space};
use iced::{Element, Event, Fill, Task, mouse};

use super::{App, Message, Selected, depth_width};
use crate::capture_editor::template_label;
use crate::drag::{self, Drag, Part};
use crate::edited::Edited;
use crate::style;
use crate::watch::{Edge, Watch};
use crate::worker::{Op, RefileTarget};

/// The width of a row's fold arrow.
const TOGGLE: f32 = 20.0;

/// Seconds since 1970, now.
fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

/// What putting headings in their place keeps track of.
#[derive(Default)]
pub(super) struct Placing {
    /// Which part of the row under the pointer it is over (R3).
    part: Part,
    /// When headings were last edited (R5).
    edited: Edited,
    /// Every heading, as last listed for a picker.
    pub(super) targets: Arc<Vec<RefileTarget>>,
}

impl App {
    /// A new last child of heading `i`, open in the editor with the cursor
    /// after its stars (R1).
    pub(super) fn add_subheading(&mut self, i: usize) -> Task<Message> {
        let mut added = None;
        self.edit_doc(|d| {
            added = Some(d.insert_heading(InsertAt::LastChild(i), &NewHeading::default())?);
            Ok(())
        });
        let Some(new) = added else {
            return Task::none();
        };
        if let Some(f) = &mut self.file {
            f.folded.remove(&i);
        }
        let _ = self.update_inner(Message::Select(Selected::Heading(new)));
        let task = self.start_editing();
        if let Some(ed) = self.file.as_mut().and_then(|f| f.editor.as_mut()) {
            use iced::widget::text_editor::{Action, Motion};
            ed.content.perform(Action::Move(Motion::End));
        }
        task
    }

    /// Where a release now drops `d`: next to or inside a heading that
    /// isn't `d`'s own or in its subtree (R3, R4), and not over a file (a
    /// file wins, S13 R10).
    pub(super) fn drop_at(&self, d: &Drag) -> Option<(HeadingRef, Part)> {
        if self.hover_file.is_some() {
            return None;
        }
        let f = self.file.as_ref().filter(|f| f.path == d.heading.path)?;
        let own = f.doc.as_ref()?.descendants(d.heading.index);
        let to = self.heading_ref(d.onto(self.hover_heading, &own)?)?;
        Some((to, self.placing.part))
    }

    /// The dragged heading was released there.
    pub(super) fn drop_heading(&mut self, d: Drag, to: HeadingRef, part: Part) {
        let heading = d.heading;
        self.run(match part {
            Part::Inside => Op::Refile {
                file: heading.path.clone(),
                heading,
                under: Some(to),
            },
            Part::Before | Part::After => Op::Reorder {
                heading,
                to,
                after: part == Part::After,
            },
        });
    }

    /// Notes when `doc`, now the text of `path`, was changed (R5, R6): at
    /// `revision`'s time for a change made elsewhere, else now.
    pub(super) fn saw(&mut self, path: &str, doc: &Document, revision: Option<Revision>) {
        let Some(root) = &self.root else { return };
        let file = root.join(path).to_string_lossy().into_owned();
        let when = revision.map_or_else(now, |r| {
            i64::try_from(r.mtime_ns / 1_000_000_000).unwrap_or_default()
        });
        if self.placing.edited.see(&file, doc, when) {
            self.save_edited();
        }
    }

    fn save_edited(&mut self) {
        // Beside the app's state; only the order is lost without it, so a
        // failure isn't worth a message on every save.
        if let Some(path) = &self.state_path
            && let Err(e) = self
                .placing
                .edited
                .save(&path.with_file_name("edited.toml"))
        {
            eprintln!("edit times: {e}");
        }
    }

    /// Reads the times kept beside the state file.
    pub(super) fn load_edited(&mut self) {
        self.placing.edited = self.state_path.as_ref().map_or_else(Edited::default, |p| {
            Edited::load(&p.with_file_name("edited.toml"))
        });
    }

    /// When each heading of the open file was last edited.
    pub(super) fn edit_times(&self, doc: &Document) -> Vec<Option<i64>> {
        let file = self.open_file_path().unwrap_or_default();
        self.placing.edited.times(&file.to_string_lossy(), doc)
    }

    /// What is kept per file goes along to its new name.
    pub(super) fn keep_for(&mut self, from: &str, to: &str) {
        let Some(root) = &self.root else { return };
        let (old, new) = (root.join(from), root.join(to));
        self.state.set_text_size(&new, self.state.text_size(&old));
        self.state
            .set_heading_sort(&new, self.state.heading_sort(&old));
        self.placing
            .edited
            .renamed(&old.to_string_lossy(), &new.to_string_lossy());
        self.save_app_state();
        self.save_edited();
    }

    /// The outline row of heading `i`: selects on a click, and while a
    /// heading is dragged shows where a release would put it (R3).
    pub(super) fn outline_row<'a>(
        &self,
        i: usize,
        depth: usize,
        toggle: Element<'a, Message>,
        line: Element<'a, Message>,
        selected: bool,
    ) -> Element<'a, Message> {
        let dragging = self.drag.is_some();
        let part = self
            .drag
            .as_ref()
            .and_then(|d| self.drop_at(d))
            .filter(|(h, _)| h.index == i)
            .map(|(_, part)| part);
        let drop_here = part == Some(Part::Inside);
        let over = self.hover_heading == Some(i);
        let now = (dragging && over).then_some(self.placing.part);
        let line = mouse_area(row![
            space::horizontal().width(depth_width(depth)),
            toggle,
            button(line)
                .on_press(Message::Select(Selected::Heading(i)))
                .width(Fill)
                .padding([4, 6])
                .style(move |theme, status| {
                    if drop_here {
                        style::drop_target(theme, status)
                    } else {
                        style::row(selected)(theme, status)
                    }
                }),
        ])
        .on_enter(Message::HoverHeading(i, true))
        .on_exit(Message::HoverHeading(i, false));
        Watch::new(line, move |event, bounds, cursor| {
            let moved = matches!(event, Event::Mouse(mouse::Event::CursorMoved { .. }));
            let at = cursor.position_in(bounds).filter(|_| dragging && moved)?;
            let part = Part::at(at.y, bounds.height);
            (now != Some(part)).then_some(Message::HoverPart(i, part))
        })
        .edge(
            match part {
                Some(Part::Before) => Some(Edge::Top),
                Some(Part::After) => Some(Edge::Bottom),
                _ => None,
            },
            // At the stars of the level it would take.
            depth_width(depth) + TOGGLE,
        )
        .into()
    }

    /// The pointer over a heading's row.
    pub(super) fn hover_row(&mut self, message: &Message) {
        match message {
            Message::HoverHeading(i, inside) => {
                drag::hover(&mut self.hover_heading, *i, *inside);
                if *inside {
                    self.placing.part = Part::default();
                }
            }
            Message::HoverPart(i, part) => {
                self.hover_heading = Some(*i);
                self.placing.part = *part;
            }
            _ => {}
        }
    }

    /// Every heading of the notes folder arrived, for the pickers.
    pub(super) fn listed(&mut self, all: Arc<Vec<RefileTarget>>) {
        if let Some(c) = &mut self.capture {
            c.offer(&all);
        }
        if let Some(r) = &mut self.refile {
            r.targets = Some(Arc::clone(&all));
        }
        self.placing.targets = all;
    }

    /// `text` was saved in `path`: what is new in it was edited now.
    pub(super) fn saw_saved(&mut self, path: &str, text: &str) {
        let doc = self
            .file
            .as_ref()
            .filter(|f| f.path == path)
            .and_then(|f| f.doc.clone())
            .filter(|d| d.text() == text);
        if let Some(doc) = doc {
            self.saw(path, &doc, None);
        }
    }

    /// The fields above capture's entry: the template, the file, the
    /// heading it goes under and the template's questions.
    pub(super) fn capture_header(&mut self, message: Message) {
        let templates = &self.template.templates;
        let Some(c) = &mut self.capture else { return };
        match message {
            Message::CaptureTemplate(label) => {
                if let Some(i) = templates.iter().position(|t| template_label(t) == label) {
                    c.choose(templates, i);
                    c.offer(&self.placing.targets);
                }
            }
            Message::CaptureFile(file) => {
                c.file = file;
                c.under = None;
                c.offer(&self.placing.targets);
            }
            Message::CaptureUnder(place) => c.under = Some(place),
            Message::CaptureUnderText(text) if text.is_empty() => c.under = None,
            Message::CaptureAnswer(i, v) => {
                if let Some(a) = c.answers.get_mut(i) {
                    *a = v;
                }
                c.expand(templates);
            }
            _ => {}
        }
    }
}
