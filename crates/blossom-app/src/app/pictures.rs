//! Pictures and other attached files in a note (S31): insert them, open,
//! show and copy them, and read the text in a picture.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use blossom_core::dates::{self, Found};
use blossom_core::{Document, PlanningKind, Timestamp};
use blossom_semantic::ocr::{self, OcrChoice};
use iced::widget::{Column, button, column, container, row, scrollable, text};
use iced::{Element, Fill, Task};

use super::{App, Message, Selected, bold, dim, open_externally, with_hint};
use crate::menu::{self, Item};
use crate::style;
use crate::summaries::{Job, Outcome, ScanJob};
use crate::worker::Request;

/// What can be done with a picture or attached file (R2, R5).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AttachmentAction {
    /// Open it with the system's program (a diagram: to edit).
    Open,
    /// Open its folder in the file manager.
    Show,
    /// Copy its full path.
    CopyPath,
    /// Copy the picture itself.
    CopyPicture,
    /// Read the text in it.
    ReadText,
}

/// What the panel with a picture's text does (R2, R3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextFound {
    /// Copy the text.
    Copy,
    /// Put it below the picture.
    Insert,
    /// Set this heading's date to the Nth found.
    Date(PlanningKind, usize),
    /// Close the panel.
    Close,
}

/// A picture as raw pixels: width, height, RGBA.
pub type Pixels = (usize, usize, Vec<u8>);

/// The picture whose text is being read, or was.
#[derive(Clone, Debug, PartialEq)]
struct Source {
    /// The note's file and what was selected in it.
    file: String,
    selected: Selected,
    /// The picture's path as the note has it.
    path: String,
}

/// The text read from a picture.
struct Read {
    from: Source,
    text: String,
    dates: Vec<Found>,
}

/// Pictures' own state.
#[derive(Default)]
pub(super) struct Pictures {
    /// The attached file just right-clicked; the menu that opens is its.
    menu: Option<String>,
    /// The picture being read.
    reading: Option<Source>,
    /// The panel with the text.
    read: Option<Read>,
}

#[cfg(test)]
impl Pictures {
    /// As if `path` were being read.
    pub(super) fn pretend_reading(&mut self, file: &str, selected: Selected, path: &str) {
        self.reading = Some(Source {
            file: file.into(),
            selected,
            path: path.into(),
        });
    }
}

/// The path of an attached file a link points to: not a web page, a mail
/// address, another heading, or an org file.
fn attached(target: &str) -> Option<&str> {
    let path = match target.strip_prefix("file:") {
        Some(p) => p,
        None if target.starts_with(['.', '/', '~']) => target,
        None => return None,
    };
    let path = path.split("::").next().unwrap_or(path);
    let org = Path::new(path)
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("org"));
    (!path.is_empty() && !org).then_some(path)
}

/// Whether `path` is a picture made of pixels, by its name.
fn bitmap(path: &str) -> bool {
    Path::new(path).extension().is_some_and(|e| {
        ["png", "jpg", "jpeg", "gif", "webp", "bmp"]
            .iter()
            .any(|x| e.eq_ignore_ascii_case(x))
    })
}

/// `text` as lines that stay text in an org file. A line starting with a
/// star would be a heading: one star, usually a bullet, becomes a dash,
/// more get a space in front. One starting with `#+` would be a keyword:
/// it gets a zero-width space, as Org's manual has it.
fn as_body(text: &str) -> String {
    let lines = text.trim().lines().map(|l| {
        let l = l.trim_end();
        let stars = l.len() - l.trim_start_matches('*').len();
        let heading = stars > 0 && (l.len() == stars || l[stars..].starts_with([' ', '\t']));
        match stars {
            1 if heading => format!("-{}", &l[1..]),
            _ if heading => format!(" {l}"),
            _ if l.starts_with("#+") => format!("\u{200b}{l}"),
            _ => l.to_string(),
        }
    });
    lines.collect::<Vec<_>>().join("\n")
}

/// Puts `text` below the first line of `range` that holds `path`, as a
/// paragraph of its own; at the end of `range` when no line does.
fn insert_below(doc: &mut Document, range: std::ops::Range<usize>, path: &str, text: &str) {
    let part = &doc.text()[range.clone()];
    let at = part.find(path).map_or(part.len(), |i| {
        part[i..].find('\n').map_or(part.len(), |n| i + n + 1)
    });
    let gap = if part[..at].is_empty() || part[..at].ends_with('\n') {
        ""
    } else {
        "\n"
    };
    let after = part[at..]
        .lines()
        .next()
        .is_some_and(|l| !l.trim().is_empty());
    let new = format!(
        "{gap}\n{}\n{}",
        as_body(text),
        if after { "\n" } else { "" }
    );
    let at = range.start + at;
    doc.replace_range(at..at, &new);
}

impl App {
    /// Messages about pictures, attached files and exports.
    pub(super) fn picture_message(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Check(m) => return self.on_check(m),
            Message::OfferExport => {
                if let Some(Selected::Heading(i)) = self.file.as_ref().map(|f| f.selected) {
                    self.offer_export(i);
                }
            }
            Message::Export(i, format) => return self.export(i, format),
            Message::ExportTo(job, to) => return self.export_to(job, to),
            Message::Exported(result) => self.exported(result),
            Message::ShowMade => {
                if let Some(file) = self.log.made().map(Path::to_path_buf) {
                    self.show_in_folder(&file);
                }
            }
            Message::InsertPicture => return App::pick_pictures(),
            Message::PicturesPicked(files) => self.attach_files(files),
            Message::LinkMenu(target) => self.pressed_attachment(&target),
            Message::Attachment(path, action) => return self.attachment_action(path, action),
            Message::PictureRead(picture) => self.copy_picture(picture),
            Message::TextRead(read) => self.text_read(read),
            Message::TextFound(action) => return self.text_found(action),
            _ => {}
        }
        Task::none()
    }

    /// Insert picture… (R1).
    pub(super) fn pick_pictures() -> Task<Message> {
        Task::perform(
            async {
                rfd::AsyncFileDialog::new()
                    .set_title("Insert pictures")
                    .add_filter(
                        "Pictures",
                        &["png", "jpg", "jpeg", "gif", "webp", "bmp", "svg"],
                    )
                    .add_filter("Any file", &["*"])
                    .pick_files()
                    .await
                    .map_or_else(Vec::new, |files| {
                        files.iter().map(|h| h.path().to_path_buf()).collect()
                    })
            },
            Message::PicturesPicked,
        )
    }

    /// Copies the files in and links them in the open note.
    pub(super) fn attach_files(&mut self, files: Vec<PathBuf>) {
        let Some(f) = self.file.as_ref().filter(|f| f.doc.is_some() && !f.missing) else {
            return;
        };
        let file = f.path.clone();
        for source in files {
            self.send(Request::AttachFile {
                file: file.clone(),
                source,
            });
        }
    }

    /// The right mouse button went down on a link or a picture; the menu
    /// that opens next is about it (R5).
    pub(super) fn pressed_attachment(&mut self, target: &str) {
        self.pictures.menu = attached(target).map(String::from);
    }

    /// The menu to open for a right click in the note.
    pub(super) fn text_target(&mut self) -> menu::Target {
        match self.pictures.menu.take() {
            Some(path) => menu::Target::Attachment(path),
            None => menu::Target::Text,
        }
    }

    /// Where `path`, as written in the open note, is.
    fn attachment(&self, path: &str) -> Option<PathBuf> {
        let (root, f) = (self.root.as_ref()?, self.file.as_ref()?);
        Some(blossom_vault::attach::resolve(root, &f.path, path))
    }

    /// Opens what a link points to that isn't on the web or a note.
    pub(super) fn open_attached(&mut self, target: &str) {
        let Some(full) = attached(target).and_then(|p| self.attachment(p)) else {
            self.say(format!("Opening links like {target} is not supported yet"));
            return;
        };
        if !full.exists() {
            self.say(format!("{} isn't there", full.display()));
        } else if let Err(e) = open_externally(&full.to_string_lossy()) {
            self.say(format!("Couldn't open {}: {e}", full.display()));
        }
    }

    /// The menu of the attached file `path` (R2, R5).
    pub(super) fn attachment_items(&self, path: &str) -> Vec<Item> {
        let there = self.attachment(path).is_some_and(|p| p.is_file());
        let item = |label, action, hint: &str| Item {
            label,
            message: there.then(|| Message::Attachment(path.to_string(), action)),
            danger: false,
            hint: if there {
                hint.to_string()
            } else {
                format!("{path} isn't there")
            },
        };
        let mut items = vec![
            item(
                "Open",
                AttachmentAction::Open,
                "Open it with the program your computer uses for such files",
            ),
            item(
                "Show in folder",
                AttachmentAction::Show,
                "Open the folder that holds it",
            ),
            item(
                "Copy path",
                AttachmentAction::CopyPath,
                "Copy where the file is, to paste it into another program",
            ),
        ];
        if bitmap(path) {
            items.push(item(
                "Copy picture",
                AttachmentAction::CopyPicture,
                "Copy the picture itself, to paste it into an email or a chat",
            ));
            let mut read = item(
                "Read text",
                AttachmentAction::ReadText,
                "Find the text and dates in the picture, on this computer",
            );
            if self.pictures.reading.is_some() {
                read.message = None;
                read.hint = "Still reading another picture".into();
            }
            items.push(read);
        }
        items
    }

    /// One of the menu's items.
    pub(super) fn attachment_action(
        &mut self,
        path: String,
        action: AttachmentAction,
    ) -> Task<Message> {
        let Some(full) = self.attachment(&path) else {
            return Task::none();
        };
        match action {
            AttachmentAction::Open => self.image_action(path),
            AttachmentAction::Show => self.show_in_folder(&full),
            AttachmentAction::CopyPath => {
                self.say("Copied the path");
                return iced::clipboard::write(full.display().to_string());
            }
            AttachmentAction::CopyPicture => {
                return Task::perform(async move { pixels(&full) }, |r| {
                    Message::PictureRead(r.map(Arc::new))
                });
            }
            AttachmentAction::ReadText => return self.read_picture(&path, full),
        }
        Task::none()
    }

    /// Opens the folder that holds `full` in the file manager.
    pub(super) fn show_in_folder(&mut self, full: &Path) {
        let folder = full.parent().unwrap_or(full);
        if let Err(e) = open_externally(&folder.display().to_string()) {
            self.say(format!("Couldn't open the file manager: {e}"));
        }
    }

    /// A picture's pixels, ready for the clipboard.
    pub(super) fn copy_picture(&mut self, picture: Result<Arc<Pixels>, String>) {
        let copied = picture.and_then(|p| {
            let (width, height, bytes) = &*p;
            let image = arboard::ImageData {
                width: *width,
                height: *height,
                bytes: bytes.as_slice().into(),
            };
            self.clipboard()
                .ok_or("no clipboard")?
                .set_image(image)
                .map_err(|e| e.to_string())
        });
        self.say(match copied {
            Ok(()) => "Copied the picture".to_string(),
            Err(e) => format!("Couldn't copy the picture: {e}"),
        });
    }

    /// Reads the text in the picture `path`, in the background (R2).
    fn read_picture(&mut self, path: &str, full: PathBuf) -> Task<Message> {
        let import = &self.config.import;
        let engine = match OcrChoice::from_config(import).and_then(|c| c.engine(import)) {
            Ok(Some(engine)) => engine,
            Ok(None) => {
                self.say("Reading text is switched off in Settings → Import");
                return Task::none();
            }
            Err(e) => {
                self.say(format!("Can't read the text: {e}"));
                return Task::none();
            }
        };
        let data_dir = self
            .template
            .data_dir
            .clone()
            .or_else(blossom_vault::config::data_dir);
        let (Some(f), Some(data_dir)) = (&self.file, data_dir) else {
            return Task::none();
        };
        let from = Source {
            file: f.path.clone(),
            selected: f.selected,
            path: path.to_string(),
        };
        let first = engine == ocr::OcrEngine::Builtin && !ocr::ocr_downloaded(&data_dir);
        self.say(if first {
            format!(
                "Reading the text in {path}: getting the model for it first, {} MB, once",
                ocr::ocr_download_mb()
            )
        } else {
            format!("Reading the text in {path}…")
        });
        self.pictures.reading = Some(from);
        let (done, answer) = iced::futures::channel::oneshot::channel();
        self.summaries.send(Job {
            graphics: blossom_semantic::Graphics::from_config(&self.config.import),
            how: blossom_semantic::Summarizer::Off,
            data_dir,
            title: String::new(),
            text: String::new(),
            tags: Vec::new(),
            scan: Some(ScanJob {
                engine,
                file: full,
                pages: blossom_vault::ScanPages::Picture,
                cache: None,
                progress: Arc::default(),
            }),
            cancel: Arc::new(AtomicBool::new(false)),
            done,
        });
        Task::perform(answer, |r| {
            let read = r.ok().and_then(|o: Outcome| o.read);
            Message::TextRead(read.unwrap_or_else(|| Err("reading stopped".into())))
        })
    }

    /// The text in the picture, or why there is none (R2–R4).
    pub(super) fn text_read(&mut self, read: Result<String, String>) {
        let Some(from) = self.pictures.reading.take() else {
            return;
        };
        match read {
            Ok(text) if text.trim().is_empty() => {
                self.say(format!("No text found in {}", from.path));
            }
            Ok(text) => {
                let dates = dates::find(&text, self.today);
                self.say(format!("Read the text in {}", from.path));
                self.pictures.read = Some(Read { from, text, dates });
            }
            Err(e) => self.say(format!("Couldn't read the text in {}: {e}", from.path)),
        }
    }

    /// The panel's buttons.
    pub(super) fn text_found(&mut self, action: TextFound) -> Task<Message> {
        if action == TextFound::Close {
            self.pictures.read = None;
            return Task::none();
        }
        let Some(read) = &self.pictures.read else {
            return Task::none();
        };
        if action == TextFound::Copy {
            let text = read.text.trim().to_string();
            self.say("Copied the text");
            return iced::clipboard::write(text);
        }
        let from = read.from.clone();
        if !self.shows(&from) {
            return Task::none();
        }
        // Back to where the picture is; an open editor is saved as it is.
        let _ = self.update_inner(Message::Select(from.selected));
        match action {
            TextFound::Insert => {
                let Some(read) = self.pictures.read.take() else {
                    return Task::none();
                };
                let range = self
                    .file
                    .as_ref()
                    .and_then(crate::file::OpenFile::edit_range);
                if let Some(range) = range {
                    self.edit_doc(|d| {
                        insert_below(d, range, &read.from.path, &read.text);
                        Ok(())
                    });
                    self.say("Inserted the text below the picture");
                }
            }
            TextFound::Date(kind, n) => {
                let Some(found) = read_date(self.pictures.read.as_ref(), n) else {
                    return Task::none();
                };
                self.set_date(kind, Some(&found));
                let what = if kind == PlanningKind::Deadline {
                    "Deadline"
                } else {
                    "Scheduled"
                };
                self.say(format!("{what} set to {}", found.date.format("%-d %b %Y")));
            }
            TextFound::Copy | TextFound::Close => {}
        }
        Task::none()
    }

    /// Whether the note `from` is about is the one open.
    fn shows(&self, from: &Source) -> bool {
        self.file
            .as_ref()
            .is_some_and(|f| f.path == from.file && f.doc.is_some() && !f.missing)
    }

    /// Closes the panel with a picture's text; whether it was open.
    pub(super) fn close_read(&mut self) -> bool {
        self.pictures.read.take().is_some()
    }

    /// The panel with a picture's text (R2, R3).
    pub(super) fn read_view(&self) -> Option<Element<'_, Message>> {
        let read = self.pictures.read.as_ref()?;
        let here = self.shows(&read.from);
        let heading = here && matches!(read.from.selected, Selected::Heading(_));
        let act = |label, action, on: bool, hint: &'static str| {
            with_hint(
                button(text(label).size(13))
                    .on_press_maybe(on.then_some(Message::TextFound(action)))
                    .padding([4, 10])
                    .style(style::outline),
                if on {
                    hint
                } else {
                    "Open the note with the picture first"
                },
            )
        };
        let mut parts = column![
            text("Text in the picture").size(18).font(bold()),
            text(&read.from.path).size(12).style(dim),
            container(scrollable(text(read.text.trim()).size(14).width(Fill)))
                .max_height(320)
                .padding(10)
                .width(Fill)
                .style(style::code_block),
        ]
        .spacing(10);
        if heading && !read.dates.is_empty() {
            let rows = read.dates.iter().enumerate().map(|(n, d)| {
                let label = match d.time {
                    Some(t) => format!("{} {}", d.date.format("%a %-d %b %Y"), t.format("%H:%M")),
                    None => d.date.format("%a %-d %b %Y").to_string(),
                };
                row![
                    text(label).size(14).width(180),
                    act(
                        "Scheduled",
                        TextFound::Date(PlanningKind::Scheduled, n),
                        true,
                        "Plan this heading for that day",
                    ),
                    act(
                        "Deadline",
                        TextFound::Date(PlanningKind::Deadline, n),
                        true,
                        "This heading is due that day",
                    ),
                ]
                .spacing(8)
                .align_y(iced::Center)
                .into()
            });
            parts = parts
                .push(
                    text("Dates in it: set one for this heading")
                        .size(13)
                        .font(bold()),
                )
                .push(
                    container(scrollable(Column::with_children(rows).spacing(6))).max_height(150),
                );
        }
        let buttons = row![
            act("Copy", TextFound::Copy, true, "Copy the whole text"),
            act(
                "Insert below",
                TextFound::Insert,
                here,
                "Put the text into the note, below the picture",
            ),
            iced::widget::space::horizontal().width(Fill),
            button(text("Close").size(13))
                .on_press(Message::TextFound(TextFound::Close))
                .padding([4, 10]),
        ]
        .spacing(8);
        Some(
            container(parts.push(buttons))
                .padding(20)
                .max_width(620)
                .style(style::modal)
                .into(),
        )
    }
}

/// The Nth date found, as a timestamp.
fn read_date(read: Option<&Read>, n: usize) -> Option<Timestamp> {
    let found = read?.dates.get(n)?;
    let mut ts = Timestamp::new(found.date, true);
    ts.time = found.time;
    Some(ts)
}

/// Reads a picture file into pixels.
fn pixels(full: &Path) -> Result<Pixels, String> {
    let image = image::ImageReader::open(full)
        .map_err(|e| e.to_string())?
        .with_guessed_format()
        .map_err(|e| e.to_string())?
        .decode()
        .map_err(|e| e.to_string())?
        .into_rgba8();
    let size = |n: u32| usize::try_from(n).unwrap_or_default();
    Ok((size(image.width()), size(image.height()), image.into_raw()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use blossom_core::Keywords;

    #[test]
    fn links_to_files_are_attachments() {
        // S31 R5.
        assert_eq!(
            attached("file:attachments/a.pdf"),
            Some("attachments/a.pdf")
        );
        assert_eq!(attached("file:a.pdf::12"), Some("a.pdf"));
        assert_eq!(attached("~/x.png"), Some("~/x.png"));
        for other in [
            "https://x.org/a.png",
            "mailto:a@b.c",
            "id:1",
            "file:b.org",
            "file:",
        ] {
            assert_eq!(attached(other), None, "{other}");
        }
        assert!(bitmap("a/B.PNG") && !bitmap("a.svg") && !bitmap("a.pdf"));
    }

    #[test]
    fn text_goes_below_its_picture() {
        // S31 R2.
        let put = |text: &str, range| {
            let mut d = Document::parse(text, Keywords::default());
            insert_below(&mut d, range, "p.png", "Read me\n* one\n** two\n*x*\n");
            assert_eq!(d.headings().len(), 2, "{}", d.text());
            d.text().to_string()
        };
        let note = "* a\nSee [[file:p.png]] here\nmore\n* b\n";
        assert_eq!(
            put(note, 0..34),
            "* a\nSee [[file:p.png]] here\n\nRead me\n- one\n ** two\n*x*\n\nmore\n* b\n"
        );
        // The picture's link is gone: at the end of the heading's text.
        assert_eq!(
            put("* a\nmore\n* b\n", 0..9),
            "* a\nmore\n\nRead me\n- one\n ** two\n*x*\n* b\n"
        );
        // The last line, without a line break.
        assert_eq!(
            put("* a\n* b\n[[file:p.png]]", 4..22),
            "* a\n* b\n[[file:p.png]]\n\nRead me\n- one\n ** two\n*x*\n"
        );
    }
}
