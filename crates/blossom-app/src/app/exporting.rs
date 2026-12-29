//! Exporting a heading as Markdown or PDF (S32).

use std::collections::HashMap;
use std::io::Write as _;
use std::path::{Path, PathBuf};

use blossom_core::export::{self, Section};
use iced::Task;

use super::{App, Message};
use crate::menu::{self, Item};
use crate::pdf;

/// What a heading is exported as.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    /// `.md`, with a folder of pictures beside it.
    Markdown,
    /// `.pdf`
    Pdf,
}

impl Format {
    fn extension(self) -> &'static str {
        match self {
            Format::Markdown => "md",
            Format::Pdf => "pdf",
        }
    }
}

/// Everything an export needs; the note itself isn't touched.
#[derive(Clone, Debug)]
pub struct Export {
    format: Format,
    title: String,
    sections: Vec<Section>,
    /// Each picture's path as written, and where it is.
    pictures: Vec<(String, PathBuf)>,
    fonts: pdf::Fonts,
}

/// What came of it: where it went and the pictures left out, or why not.
pub type Exported = Result<(PathBuf, usize), String>;

impl App {
    /// Offers the formats for heading `i`, where the pointer is (R1).
    pub(super) fn offer_export(&mut self, i: usize) {
        let at = self.pointer_at.unwrap_or(iced::Point::new(600.0, 120.0));
        self.open_menu(menu::Target::Export(i), at);
    }

    /// The formats, as a menu.
    pub(super) fn export_items(i: usize) -> Vec<Item> {
        let item = |label, format, hint: &str| Item {
            label,
            message: Some(Message::Export(i, format)),
            danger: false,
            hint: hint.into(),
        };
        vec![
            item(
                "PDF file",
                Format::Pdf,
                "To read, print or send: looks the same everywhere",
            ),
            item(
                "Markdown file",
                Format::Markdown,
                "Text that many other programs open; pictures go into a folder beside it",
            ),
        ]
    }

    /// Asks where heading `i` goes (R1).
    pub(super) fn export(&mut self, i: usize, format: Format) -> Task<Message> {
        let Some(f) = &self.file else {
            return Task::none();
        };
        let (Some(doc), Some(root)) = (&f.doc, &self.root) else {
            return Task::none();
        };
        let sections = export::sections(doc, i);
        let Some(heading) = doc.heading(i) else {
            return Task::none();
        };
        let title = export::file_name(&heading.title);
        let pictures = export::pictures(&sections)
            .into_iter()
            .map(|p| {
                let full = blossom_vault::attach::resolve(root, &f.path, &p);
                (p, full)
            })
            .collect();
        let job = Export {
            format,
            title: title.clone(),
            sections,
            pictures,
            fonts: pdf::Fonts {
                text: self.config.appearance.read_font.clone(),
                code: self.config.appearance.editor_font.clone(),
            },
        };
        let extension = format.extension();
        Task::perform(
            async move {
                let to = rfd::AsyncFileDialog::new()
                    .set_title("Export")
                    .set_file_name(format!("{title}.{extension}"))
                    .add_filter(extension.to_uppercase(), &[extension])
                    .save_file()
                    .await?;
                Some((Box::new(job), to.path().to_path_buf()))
            },
            |chosen| {
                chosen.map_or(Message::Exported(None), |(job, to)| {
                    Message::ExportTo(job, to)
                })
            },
        )
    }

    /// Writes the export on a thread of its own.
    pub(super) fn export_to(&mut self, job: Box<Export>, to: PathBuf) -> Task<Message> {
        self.say(format!("Exporting “{}”…", job.title));
        let (done, answer) = iced::futures::channel::oneshot::channel();
        let started = std::thread::Builder::new()
            .name("export".into())
            .spawn(move || {
                let _ = done.send(run(&job, &to));
            });
        if let Err(e) = started {
            self.say(format!("Couldn't export: {e}"));
            return Task::none();
        }
        Task::perform(answer, |r| {
            Message::Exported(Some(r.unwrap_or_else(|_| Err("it stopped".into()))))
        })
    }

    /// Says how it went, with Show in folder (R6).
    pub(super) fn exported(&mut self, result: Option<Exported>) {
        match result {
            None => {}
            Some(Ok((to, left_out))) => {
                let missing = match left_out {
                    0 => String::new(),
                    1 => "; 1 picture couldn't be read".into(),
                    n => format!("; {n} pictures couldn't be read"),
                };
                self.done(format!("Exported to {}{missing}", to.display()));
                self.log.offer_folder(to);
            }
            Some(Err(e)) => {
                self.log.push(
                    crate::log::Kind::Error,
                    format!("Couldn't export: {e}"),
                    std::time::Instant::now(),
                );
                self.refresh_log();
            }
        }
    }
}

/// Where it goes: the file chosen, with the format's extension.
///
/// # Errors
///
/// The name with the extension is taken; the picker only asked about the
/// one without.
fn destination(format: Format, chosen: &Path) -> Result<PathBuf, String> {
    let right = chosen.extension().is_some_and(|e| {
        e.eq_ignore_ascii_case(format.extension())
            || (format == Format::Markdown && e.eq_ignore_ascii_case("markdown"))
    });
    if right {
        return Ok(chosen.to_path_buf());
    }
    let mut name = chosen.as_os_str().to_owned();
    name.push(".");
    name.push(format.extension());
    let to = PathBuf::from(name);
    if to.exists() {
        return Err(format!(
            "{} is already there; choose that name to replace it",
            to.display()
        ));
    }
    Ok(to)
}

/// Writes `job` to `chosen` (R3–R5).
fn run(job: &Export, chosen: &Path) -> Exported {
    let to = destination(job.format, chosen)?;
    match job.format {
        Format::Markdown => markdown(job, &to),
        Format::Pdf => {
            let mut pictures = HashMap::new();
            for (written, full) in &job.pictures {
                if let Ok(p) = pdf::picture(full) {
                    pictures.insert(written.clone(), p);
                }
            }
            let bytes = pdf::write(&job.title, &job.sections, &job.fonts, &pictures)?;
            replace(&to, &bytes)?;
            Ok((to, job.pictures.len() - pictures.len()))
        }
    }
}

/// Puts `bytes` at `to` in one step: a failure leaves what was there.
fn replace(to: &Path, bytes: &[u8]) -> Result<(), String> {
    let dir = to.parent().ok_or("no folder")?;
    let name = to.file_name().ok_or("no name")?.to_string_lossy();
    let part = dir.join(format!(".{name}.{}.part", std::process::id()));
    let write = || {
        let mut file = std::fs::File::create_new(&part)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        std::fs::rename(&part, to)
    };
    write().map_err(|e| {
        let _ = std::fs::remove_file(&part);
        format!("{}: {e}", to.display())
    })
}

/// The pictures an export has written, taken back unless it succeeds.
#[derive(Default)]
struct Written {
    files: Vec<PathBuf>,
    /// The folder, when it wasn't there before.
    folder: Option<PathBuf>,
}

impl Drop for Written {
    fn drop(&mut self) {
        for f in &self.files {
            let _ = std::fs::remove_file(f);
        }
        if let Some(d) = &self.folder {
            let _ = std::fs::remove_dir(d); // only if nothing else is in it
        }
    }
}

fn markdown(job: &Export, to: &Path) -> Exported {
    let stem = to.file_stem().ok_or("no name")?.to_string_lossy();
    let folder_name = format!("{stem}-files");
    let folder = to.with_file_name(&folder_name);
    let mut written = Written::default();
    let mut links: HashMap<&str, String> = HashMap::new();
    for (path, full) in &job.pictures {
        let Ok(bytes) = std::fs::read(full) else {
            continue;
        };
        if !folder.exists() {
            std::fs::create_dir(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;
            written.folder = Some(folder.clone());
        }
        let name = place(&folder, full, &bytes, &mut written.files)?;
        links.insert(path, format!("{folder_name}/{name}"));
    }
    let text = export::markdown(&job.sections, &|p| links.get(p).cloned());
    replace(to, text.as_bytes())?;
    let left_out = job.pictures.len() - links.len();
    std::mem::take(&mut written.files);
    written.folder = None;
    Ok((to.to_path_buf(), left_out))
}

/// Copies a picture into `folder` and gives its name there. A file that
/// is there stays: the same picture is used again, another one of that
/// name makes this one `name-2`.
fn place(
    folder: &Path,
    full: &Path,
    bytes: &[u8],
    written: &mut Vec<PathBuf>,
) -> Result<String, String> {
    let part = |p: Option<&std::ffi::OsStr>| p.map(|s| s.to_string_lossy().into_owned());
    let stem = part(full.file_stem()).unwrap_or_else(|| "picture".into());
    let extension = part(full.extension()).map_or_else(String::new, |e| format!(".{e}"));
    for n in 1..10_000 {
        let name = if n == 1 {
            format!("{stem}{extension}")
        } else {
            format!("{stem}-{n}{extension}")
        };
        let to = folder.join(&name);
        match std::fs::File::create_new(&to) {
            Ok(mut file) => {
                written.push(to.clone());
                file.write_all(bytes)
                    .map_err(|e| format!("{}: {e}", to.display()))?;
                return Ok(name);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                if std::fs::read(&to).is_ok_and(|there| there == bytes) {
                    return Ok(name);
                }
            }
            Err(e) => return Err(format!("{}: {e}", to.display())),
        }
    }
    Err(format!("{} is full", folder.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use blossom_core::{Document, Keywords};
    use std::fmt::Write as _;

    fn job(format: Format, text: &str, vault: &Path) -> Export {
        let doc = Document::parse(text, Keywords::default());
        let sections = export::sections(&doc, 0);
        Export {
            format,
            title: "Trip".into(),
            pictures: export::pictures(&sections)
                .into_iter()
                .map(|p| (p.clone(), vault.join(p)))
                .collect(),
            sections,
            fonts: pdf::Fonts::default(),
        }
    }

    fn names(dir: &Path) -> Vec<String> {
        let mut all: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        all.sort();
        all
    }

    fn png(path: &Path, shade: u8) {
        image::RgbaImage::from_pixel(40, 20, image::Rgba([shade, 90, 160, 255]))
            .save(path)
            .unwrap();
    }

    #[test]
    fn markdown_takes_its_pictures_along() {
        // S32 R3.
        let (vault, out) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        std::fs::create_dir(vault.path().join("b")).unwrap();
        png(&vault.path().join("p.png"), 1);
        png(&vault.path().join("b/p.png"), 2);
        let text = "* a\n[[file:p.png]]\n[[file:b/p.png]]\n[[file:gone.png]]\n";
        let job = job(Format::Markdown, text, vault.path());
        let to = out.path().join("Trip.md");
        for _ in 0..2 {
            // Again over the first one: the same files, nothing piles up.
            assert_eq!(run(&job, &to), Ok((to.clone(), 1)));
            assert_eq!(names(out.path()), ["Trip-files", "Trip.md"]);
            assert_eq!(names(&out.path().join("Trip-files")), ["p-2.png", "p.png"]);
        }
        let md = std::fs::read_to_string(&to).unwrap();
        assert!(md.contains("![p.png](Trip-files/p.png)"), "{md}");
        assert!(md.contains("![p.png](Trip-files/p-2.png)"), "{md}");
        assert!(md.contains("*Picture missing: gone.png*"), "{md}");
        // Without pictures: no folder.
        let plain = super::tests::job(Format::Markdown, "* a\ntext\n", vault.path());
        let to = out.path().join("Plain");
        assert_eq!(
            run(&plain, &to),
            Ok((out.path().join("Plain.md"), 0)),
            "the extension is added"
        );
        assert_eq!(names(out.path()), ["Plain.md", "Trip-files", "Trip.md"]);
        // The picker asked about "Plain", not about "Plain.md".
        assert!(run(&plain, &to).unwrap_err().contains("already there"));
    }

    #[test]
    fn a_failed_export_leaves_nothing_behind() {
        // S32 R5.
        let (vault, out) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        png(&vault.path().join("p.png"), 1);
        let text = "* a\n[[file:p.png]]\n";
        // A folder has the file's name: it can't be replaced.
        for (format, name) in [(Format::Markdown, "x.md"), (Format::Pdf, "x.pdf")] {
            let to = out.path().join(name);
            std::fs::create_dir(&to).unwrap();
            std::fs::write(to.join("inside"), "").unwrap();
            assert!(run(&job(format, text, vault.path()), &to).is_err());
        }
        assert_eq!(names(out.path()), ["x.md", "x.pdf"]);
    }

    #[test]
    fn pdf_has_the_text_pictures_and_links() {
        // S32 R4.
        let (vault, out) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        png(&vault.path().join("p.png"), 1);
        std::fs::write(
            vault.path().join("d.svg"),
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"200\" height=\"80\">\
             <rect x=\"10\" y=\"10\" width=\"180\" height=\"60\" fill=\"#cde\" stroke=\"#246\"/></svg>",
        )
        .unwrap();
        let mut text = String::from(
            "* TODO Trip to Riga, поездка, 旅行 :travel:\nSCHEDULED: <2027-01-05 Tue 10:00>\n\
             *Pack* /light/, _well_ +badly+ and see [[https://example.org/a][the site]]. \
             Set ~TZ=x~ first.\n\nПривет, мир. 你好，世界。\n\n\
             - [X] tickets\n- [ ] bags\n  1. the blue one\n  2. a long line that goes on until it has to \
             wrap, because there are more words in it than fit beside the number\n\n\
             | City | Nights | Notes |\n|---+---+---|\n| Riga | 2 | near the market, bring cash \
             for the first evening because the machine there is often empty |\n| Cēsis | 1 | |\n\n\
             #+begin_src sh\nfor i in 1 2; do\n    echo $i\ndone\n#+end_src\n\n\
             #+begin_quote\nGo slow.\n\nLook up.\n#+end_quote\n\n\
             [[file:p.png]]\n\n[[file:d.svg]]\n\n[[file:gone.png]]\n** Day one\n",
        );
        for n in 1..=60 {
            let _ = write!(text, "Line {n} of a long day.\n\n");
        }
        let to = out.path().join("Trip.pdf");
        let job = job(Format::Pdf, &text, vault.path());
        assert_eq!(run(&job, &to), Ok((to.clone(), 1)));
        assert_eq!(names(out.path()), ["Trip.pdf"]);
        let bytes = std::fs::read(&to).unwrap();
        if let Some(dir) = crate::snap::wanted() {
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("export.pdf"), &bytes).unwrap();
        }
        // Fonts go in as the characters used, not whole.
        assert!(bytes.len() < 1_000_000, "{} bytes", bytes.len());
        let has = |s: &str| bytes.windows(s.len()).any(|w| w == s.as_bytes());
        assert!(has("https://example.org/a"));
        assert!(has("/Subtype /Image") || has("/Subtype/Image"));
        assert!(has("/ToUnicode"));
    }
}
