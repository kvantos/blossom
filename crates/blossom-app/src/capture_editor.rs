//! Capture in the normal editor: pick a template, answer its prompts, then
//! write the entry in the same editor as a section (the same keys, Emacs
//! ones included, and list continuation; the cursor starts where `%?` was).
//! Saving (Ctrl/Cmd+Enter or Save) files it at the template's target;
//! Escape discards it, asking once more when something was typed. Changing
//! the template or an answer re-expands the entry until you type in it.
//! The entry isn't in a file yet, so it keeps its own undo history.

use std::time::Instant;

use blossom_core::Keywords;
use blossom_core::capture::{self, Context};
use blossom_vault::config::Template;
use chrono::NaiveDateTime;
use iced::widget::text_editor::{Content, Cursor, Position};
use iced::widget::{
    Column, button, combo_box, pick_list, row, space, text, text_editor, text_input,
};
use iced::{Element, Fill, Font, Theme};

use crate::app::{Message, dim, with_hint};
use crate::editor;
use crate::file::{Group, TYPING_GROUP, UNDO_LIMIT};
use crate::fonts;
use crate::settings::Settings;
use crate::style;

/// The editor's widget id, for focusing.
pub const EDITOR: &str = "capture-editor";

/// One undo step: the text and cursor before a change.
type Step = (String, Cursor);

/// An import's summary being written in the background (S20 R11). When
/// it goes (the entry saved, discarded or replaced), the job is stopped.
#[derive(Debug)]
pub struct PendingSummary {
    /// Which job it is, to match its answer.
    pub id: u64,
    /// When it started (or the download it waits for ended).
    pub since: Instant,
    /// Tells the job to stop.
    pub cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
    /// Waiting for the model's download: the title and text to summarise,
    /// and the scan to read first.
    pub waiting: Option<Waiting>,
    /// How far reading a scan has got (S20 R13); `None` once it is read,
    /// or with no scan.
    pub reading:
        Option<std::sync::Arc<std::sync::Mutex<Option<blossom_semantic::ocr::OcrProgress>>>>,
    /// The line to show instead, once the job failed: why.
    pub failed: Option<String>,
    /// The model's download while waiting for it: MB done and in all.
    pub download: Option<(u64, u64)>,
}

impl Drop for PendingSummary {
    fn drop(&mut self) {
        self.cancel
            .store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

impl PendingSummary {
    /// The line above the entry.
    pub fn status(&self, now: Instant) -> String {
        use blossom_semantic::ocr::OcrProgress;
        if let Some(line) = &self.failed {
            return line.clone();
        }
        if self.waiting.is_some() {
            return match self.download {
                Some((done, total)) => {
                    format!("Downloading the summary model: {done} of {total} MB")
                }
                None => "Waiting for the summary model…".to_string(),
            };
        }
        let reading = self
            .reading
            .as_ref()
            .and_then(|r| r.lock().ok().and_then(|p| *p));
        match reading {
            Some(OcrProgress::Downloading(done, total)) => format!(
                "Downloading the text-reading model: {} of {} MB",
                done / 1_000_000,
                total.div_ceil(1_000_000)
            ),
            Some(OcrProgress::Page(n, total)) if total > 1 => {
                format!("Reading the scan: page {n} of {total}")
            }
            Some(OcrProgress::Page(..)) => "Reading the scan…".to_string(),
            None => format!(
                "Summarising… ({} s)",
                now.saturating_duration_since(self.since).as_secs()
            ),
        }
    }
}

/// A job waiting for the summary model's download.
#[derive(Debug)]
pub struct Waiting {
    /// The entry's title.
    pub title: String,
    /// The file's text.
    pub text: String,
    /// A scan to read first.
    pub scan: Option<crate::summaries::ScanJob>,
}

/// A heading the entry can go under.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place(pub String);

impl std::fmt::Display for Place {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// The entry being captured.
pub struct CaptureEditor {
    /// Index into the templates.
    pub template: usize,
    /// The file the entry goes to: the template's, or the open file for a
    /// template that follows it (S13 R1); the header's picker changes it.
    pub file: String,
    /// The file open when capture started, if any.
    open_file: Option<String>,
    /// The first-level headings of `file`, to search (S28 R2).
    pub places: combo_box::State<Place>,
    /// The heading chosen among them; none: where the template says.
    pub under: Option<Place>,
    /// The template's prompts.
    pub prompts: Vec<String>,
    /// One answer per prompt.
    pub answers: Vec<String>,
    /// The entry being written.
    pub content: Content,
    /// The entry was typed in, so it is no longer re-expanded.
    pub edited: bool,
    /// The capture time, fixed when capture opened.
    pub now: NaiveDateTime,
    /// Escape was pressed once on a typed-in entry; again discards it.
    pub discard_warned: bool,
    /// The metadata panel's fields for the entry's heading (S14 R5).
    pub inputs: crate::meta::Inputs,
    /// An imported file's entry (S20 R8): the files stored for it, removed
    /// again when it's discarded. It goes to the bottom of `file`, whose
    /// attachments folder holds them, so the file can't be changed.
    pub import: Option<Vec<String>>,
    /// The imported file's summary, while it is being written (S20 R11).
    pub summary: Option<PendingSummary>,
    /// An import made from the Import template, which says where it goes
    /// (S20 R10), rather than the built-in entry.
    pub import_template: bool,
    undo: Vec<Step>,
    redo: Vec<Step>,
    last_typing: Option<Instant>,
}

impl CaptureEditor {
    /// Capture with template `template`, while `open_file` is open.
    #[must_use]
    pub fn new(
        templates: &[Template],
        template: usize,
        now: NaiveDateTime,
        open_file: Option<&str>,
    ) -> CaptureEditor {
        let mut c = CaptureEditor {
            template,
            file: String::new(),
            open_file: open_file.map(String::from),
            places: combo_box::State::default(),
            under: None,
            prompts: Vec::new(),
            answers: Vec::new(),
            content: Content::new(),
            summary: None,
            import_template: false,
            edited: false,
            now,
            discard_warned: false,
            inputs: crate::meta::Inputs::default(),
            import: None,
            undo: Vec::new(),
            redo: Vec::new(),
            last_typing: None,
        };
        c.choose(templates, template);
        c
    }

    /// Offers the first-level headings of the file the entry goes to
    /// (S28 R2); a heading chosen in another file is dropped.
    pub fn offer(&mut self, all: &[crate::worker::RefileTarget]) {
        let mut places: Vec<Place> = Vec::new();
        for t in all.iter().filter(|t| t.path == self.file && t.level == 1) {
            // Two with one name can't be told apart: the first is meant.
            if let Some(h) = &t.heading
                && !h.title.is_empty()
                && !places.iter().any(|p| p.0 == h.title)
            {
                places.push(Place(h.title.clone()));
            }
        }
        if self.under.as_ref().is_some_and(|u| !places.contains(u)) {
            self.under = None;
        }
        if self.places.options() != places {
            self.places = combo_box::State::new(places);
        }
    }

    /// Switches to template `index`, keeping answers to prompts it shares.
    pub fn choose(&mut self, templates: &[Template], index: usize) {
        let Some(t) = templates.get(index) else {
            return;
        };
        self.template = index;
        self.file = match &self.open_file {
            Some(open) if t.follows_open_file => open.clone(),
            _ => t.file.clone(),
        };
        let old: Vec<(String, String)> = self
            .prompts
            .iter()
            .cloned()
            .zip(self.answers.iter().cloned())
            .collect();
        self.prompts = capture::prompts(&t.template);
        self.answers = self
            .prompts
            .iter()
            .map(|p| {
                old.iter()
                    .find(|(q, _)| q == p)
                    .map_or_else(String::new, |(_, a)| a.clone())
            })
            .collect();
        self.edited = false;
        self.expand(templates);
    }

    /// Re-expands the template into the editor, unless it was typed in.
    pub fn expand(&mut self, templates: &[Template]) {
        if self.edited {
            return;
        }
        let Some(t) = templates.get(self.template) else {
            return;
        };
        let ctx = Context {
            now: self.now,
            answers: self
                .prompts
                .iter()
                .cloned()
                .zip(self.answers.iter().cloned())
                .collect(),
            ..Context::default()
        };
        let e = capture::expand(&t.template, &ctx);
        self.content = Content::with_text(&e.text);
        let before = &e.text[..e.cursor];
        let line = before.matches('\n').count();
        let column = before.len() - before.rfind('\n').map_or(0, |i| i + 1);
        self.content.move_to(Cursor {
            position: Position { line, column },
            selection: None,
        });
        // A fresh entry: nothing to undo into.
        self.undo.clear();
        self.redo.clear();
        self.last_typing = None;
    }

    /// Runs `change` on the entry; when it reports a change, that becomes
    /// an undo step (typing joins the step before while keys keep coming).
    pub fn edit(&mut self, group: Group, change: impl FnOnce(&mut Content) -> bool) {
        let before = (self.content.text(), self.content.cursor());
        if !change(&mut self.content) {
            return;
        }
        let now = Instant::now();
        let joins = group == Group::Typing
            && self
                .last_typing
                .is_some_and(|t| now.duration_since(t) < TYPING_GROUP);
        if !joins {
            self.undo.push(before);
            if self.undo.len() > UNDO_LIMIT {
                self.undo.remove(0);
            }
        }
        self.last_typing = (group == Group::Typing).then_some(now);
        self.redo.clear();
        self.edited = true;
        self.discard_warned = false;
    }

    /// Undoes (or with `redo`, redoes) a step; whether there was one.
    pub fn undo(&mut self, redo: bool) -> bool {
        let (from, to) = if redo {
            (&mut self.redo, &mut self.undo)
        } else {
            (&mut self.undo, &mut self.redo)
        };
        let Some((text, cursor)) = from.pop() else {
            return false;
        };
        to.push((self.content.text(), self.content.cursor()));
        self.content = Content::with_text(&text);
        self.content.move_to(cursor);
        self.last_typing = None;
        true
    }

    /// What reading an import gave, as one undoable step (S20 R11, R13):
    /// the scan's note taken out when `read` (its text was found) and
    /// `summary` put in. The cursor stays on the line it was on.
    pub fn add_reading(&mut self, summary: Option<&blossom_semantic::Summary>, read: bool) {
        let old = self.content.text();
        let mut new = if read {
            blossom_vault::without_scan_note(&old)
        } else {
            old.clone()
        };
        if let Some(summary) = summary {
            new = blossom_vault::with_summary(&new, &summary.org(), &summary.tags);
        }
        if new == old {
            return;
        }
        let (before, after) = (old.lines().count(), new.lines().count());
        // Lines from the first one that changed move down.
        let first = old
            .lines()
            .zip(new.lines())
            .position(|(a, b)| a != b)
            .unwrap_or(0);
        self.edit(Group::Single, |c| {
            let mut cursor = c.cursor();
            if cursor.position.line > first {
                cursor.position.line = (cursor.position.line + after).saturating_sub(before);
            }
            *c = Content::with_text(&new);
            c.move_to(Cursor {
                position: cursor.position,
                selection: None,
            });
            true
        });
    }

    /// The entry text.
    #[must_use]
    pub fn entry(&self) -> String {
        self.content.text()
    }

    /// Capture opened on an imported file's `entry` for `file` (S20 R8);
    /// `written` are the files stored for it.
    #[must_use]
    /// `template` is the Import template's index (S20 R10), whose place
    /// the entry goes to; `None` for the built-in one (the bottom of the
    /// file). `cursor` is a byte offset into `entry`.
    pub fn imported(
        templates: &[Template],
        now: NaiveDateTime,
        file: &str,
        (entry, cursor): (&str, usize),
        written: Vec<String>,
        template: Option<usize>,
    ) -> CaptureEditor {
        let mut c = CaptureEditor::new(templates, template.unwrap_or(0), now, None);
        c.file = file.to_string();
        c.content = Content::with_text(entry);
        let before = &entry[..cursor.min(entry.len())];
        c.content.move_to(Cursor {
            position: Position {
                line: before.matches('\n').count(),
                column: before.len() - before.rfind('\n').map_or(0, |i| i + 1),
            },
            selection: None,
        });
        c.import_template = template.is_some();
        // Typed in, as far as Esc is concerned: discarding asks first.
        c.edited = true;
        c.import = Some(written);
        c
    }
}

/// `TODO` in the template picker: the template's name.
pub fn template_label(t: &Template) -> String {
    // The name only; the key is a `blsm` detail (S07 R5, UX review F3).
    t.name.clone()
}

/// Where the entry goes, the template, Discard and Save.
fn header<'a>(
    c: &'a CaptureEditor,
    templates: &'a [Template],
    files: &[String],
) -> Element<'a, Message> {
    let labels: Vec<String> = templates.iter().map(template_label).collect();
    let current = templates.get(c.template).map(template_label);
    let target = templates
        .get(c.template)
        .map_or_else(String::new, |t| t.target.describe());
    // The label already says "under".
    let target = target.strip_prefix("under ").unwrap_or(&target);
    let target = format!("{target}, or a heading");
    let mut choices: Vec<String> = files.to_vec();
    if !choices.contains(&c.file) {
        choices.insert(0, c.file.clone());
    }
    let save = if cfg!(target_os = "macos") {
        "⌘Enter"
    } else {
        "Ctrl+Enter"
    };
    if c.import.is_some() {
        return row![
            text(format!("Imported, goes to the bottom of {}", c.file))
                .size(13)
                .style(dim),
            space::horizontal().width(Fill),
            with_hint(
                button(text("Discard").size(13))
                    .on_press(Message::CaptureCancel)
                    .padding([3, 10])
                    .style(crate::style::outline),
                "Don't import it: the copied file is removed (Esc)",
            ),
            with_hint(
                button(text("Save").size(13))
                    .on_press(Message::CaptureSave)
                    .padding([3, 10]),
                format!("Save the note ({save})"),
            ),
        ]
        .spacing(10)
        .align_y(iced::Center)
        .into();
    }
    row![
        text("New entry in").size(13).style(dim),
        with_hint(
            pick_list(choices, Some(c.file.clone()), Message::CaptureFile)
                .text_size(13)
                .padding([3, 8]),
            "The file the entry goes into",
        ),
        text("under").size(13).style(dim),
        with_hint(
            combo_box(&c.places, &target, c.under.as_ref(), Message::CaptureUnder)
                .on_input(Message::CaptureUnderText)
                .size(13.0)
                .padding([3, 8])
                .width(240),
            "A heading of that file to put the entry in: type to search. \
             Empty: where the template says",
        ),
        space::horizontal().width(Fill),
        with_hint(
            pick_list(labels, current, Message::CaptureTemplate)
                .text_size(13)
                .padding([3, 8]),
            "The capture template: what the new entry starts with (blsm capture -t takes its key)",
        ),
        with_hint(
            button(text("Discard").size(13))
                .on_press(Message::CaptureCancel)
                .padding([3, 10])
                .style(crate::style::outline),
            "Throw this entry away (Esc)",
        ),
        with_hint(
            button(text("Save").size(13))
                .on_press(Message::CaptureSave)
                .padding([3, 10]),
            format!("Save the entry into the file ({save})"),
        )
    ]
    .spacing(10)
    .align_y(iced::Center)
    .into()
}

/// How the text being written looks.
pub struct Look<'a> {
    /// The appearance choices.
    pub settings: &'a Settings,
    /// The size for the file it goes to (S30 R2).
    pub size: u32,
    /// The font for larger Chinese characters (S30 R3).
    pub cjk: Option<&'static str>,
}

/// Capture, in the main area.
pub fn view<'a>(
    c: &'a CaptureEditor,
    templates: &'a [Template],
    files: &[String],
    keywords: &Keywords,
    look: &Look<'_>,
    panel: Option<Element<'a, Message>>,
    toolbar: Element<'a, Message>,
) -> Element<'a, Message> {
    let Look {
        settings,
        size,
        cjk,
    } = *look;
    let font = fonts::named(settings.editor_font.as_deref(), Font::MONOSPACE);
    let mut parts: Vec<Element<'a, Message>> = vec![header(c, templates, files)];
    if let Some(s) = &c.summary {
        parts.push(text(s.status(Instant::now())).size(13).style(dim).into());
    }
    if c.discard_warned {
        parts.push(
            text("Press Esc again to discard this entry, or keep typing.")
                .size(13)
                .style(|theme: &Theme| text::Style {
                    color: Some(theme.extended_palette().danger.base.color),
                })
                .into(),
        );
    }
    for (i, prompt) in c.prompts.iter().enumerate() {
        let value = c.answers.get(i).map_or("", String::as_str);
        parts.push(
            row![
                text(prompt.as_str()).size(13).width(110),
                text_input(prompt, value)
                    .on_input(move |v| Message::CaptureAnswer(i, v))
                    .size(13)
                    .padding([3, 6]),
            ]
            .spacing(8)
            .align_y(iced::Center)
            .into(),
        );
    }
    parts.extend(panel);
    parts.push(toolbar);
    parts.push(
        text_editor(&c.content)
            .id(EDITOR)
            .on_action(Message::EditorAction)
            .key_binding(editor::bindings(
                Message::EditorCommand,
                settings.emacs_keys,
            ))
            .highlight_with::<editor::Org>(
                editor::Settings {
                    keywords: keywords.clone(),
                    family: font.family,
                    cjk,
                    findings: Vec::new(),
                },
                editor::format,
            )
            .font(font)
            .size(size)
            .line_height(editor::line_height(&c.content, settings.cjk_size))
            .padding(12)
            .height(Fill)
            .style(style::editor)
            .into(),
    );
    Column::with_children(parts)
        .spacing(10)
        .padding([16, 20])
        .height(Fill)
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::widget::text_editor::{Action, Edit};

    fn templates() -> Vec<Template> {
        blossom_vault::config::Config::default()
            .templates()
            .unwrap()
    }

    #[test]
    fn starts_at_the_cursor_mark_and_undoes_its_own_edits() {
        let t = templates();
        let now = chrono::NaiveDate::from_ymd_opt(2026, 11, 27)
            .unwrap()
            .and_hms_opt(9, 0, 0)
            .unwrap();
        let mut c = CaptureEditor::new(&t, 0, now, None);
        let start = c.entry();
        c.edit(Group::Single, |ct| {
            ct.perform(Action::Edit(Edit::Insert('x')));
            true
        });
        assert!(c.edited);
        assert_ne!(c.entry(), start);
        assert!(c.undo(false));
        assert_eq!(c.entry(), start);
        assert!(!c.undo(false));
        assert!(c.undo(true));
        assert_ne!(c.entry(), start);
        // No change, no step.
        c.edit(Group::Single, |_| false);
        assert!(c.undo(false));
        assert!(!c.undo(false));
    }
}
