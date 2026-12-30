//! Importing a file as a note (S20): the original is copied into the
//! attachments folder of the file the note goes to, an email's own
//! attachments beside it, and the entry is built for capture. Importing the
//! same file twice finds the first note instead of making a copy (R4).

use std::fmt::Write as _;

use blossom_core::Timestamp;
use blossom_core::capture::{self, Context, Expanded};
use blossom_import::document::{self, Extracted, Problem};
use blossom_import::{Kind, Source, email, file_stem};
use chrono::NaiveDateTime;
use sha2::{Digest, Sha256};

use crate::Vault;
use crate::ops::OpError;

/// An import ready to be filed: the entry, and the files written for it
/// (removed again by [`Vault::discard_import`] when it isn't).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Prepared {
    /// The Org entry, `* Title` …
    pub entry: String,
    /// The heading's title.
    pub title: String,
    /// What was imported.
    pub kind: Kind,
    /// The text taken from it (a document's text, an email's body), for
    /// the summary and search (S20 R7, R15).
    pub text: String,
    /// Why there is no text, or only some.
    pub problem: Option<Problem>,
    /// The SHA-256 of the file, as in `:SHA256:`.
    pub sha256: String,
    /// What OCR should read (S20 R13): a PDF's pages without text, or the
    /// picture itself; `None` when there is nothing to read.
    pub scan: Option<ScanPages>,
    /// The vault-relative paths of the files stored for it.
    pub written: Vec<String>,
    /// An Import template's placeholders and their values (S20 R10):
    /// `%:from`, `%:to`, `%:subject`, `%:date`, `%:file`, `%a`, `%(body)`.
    pub fields: Vec<(String, String)>,
}

/// What OCR reads in an import (S20 R13).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ScanPages {
    /// These 1-based pages of a PDF.
    Pdf(Vec<u32>),
    /// The imported picture.
    Picture,
}

impl Prepared {
    /// The entry from an Import template (S20 R10): `template` expanded
    /// with the import's placeholders, and the built-in entry's property
    /// drawer added to its first heading (a heading made of the first
    /// line when it has none). `%(summary)` is left for the summary.
    #[must_use]
    pub fn with_template(&self, template: &str, now: NaiveDateTime) -> Expanded {
        let ctx = Context {
            now,
            fields: self.fields.clone(),
            ..Context::default()
        };
        let e = capture::expand(template, &ctx);
        let lines: Vec<&str> = e.text.split('\n').collect();
        let at = lines.iter().position(|l| l.starts_with('*')).unwrap_or(0);
        // A template with a drawer of its own gets these properties in it,
        // as Org reads only the first drawer (S25 R10).
        let own = lines
            .get(at + 1)
            .is_some_and(|l| l.trim() == ":PROPERTIES:");
        let mut props = drawer(&self.entry);
        if !own {
            props.insert(0, ":PROPERTIES:");
            props.push(":END:");
        }
        let block = props.join("\n");
        let at = if own { at + 1 } else { at };
        let head = lines[..=at].join("\n");
        let tail = lines[at + 1..].join("\n");
        let mut text = format!("{head}\n{block}");
        if at + 1 < lines.len() {
            text.push('\n');
            text.push_str(&tail);
        }
        // A cursor below the heading line moves down past the drawer.
        let cursor = if e.cursor > head.len() {
            e.cursor + block.len() + 1
        } else {
            e.cursor
        };
        Expanded { text, cursor }
    }
}

/// The property lines of `entry`'s first drawer.
fn drawer(entry: &str) -> Vec<&str> {
    entry
        .lines()
        .skip_while(|l| l.trim() != ":PROPERTIES:")
        .skip(1)
        .take_while(|l| l.trim() != ":END:")
        .collect()
}

/// What the built-in entry has under its drawer: an email's body and
/// attachment links, or a note on why there is no summary.
fn under_drawer(entry: &str) -> String {
    match entry.find("\n:END:\n") {
        Some(at) => entry[at + "\n:END:\n".len()..].to_string(),
        None => String::new(),
    }
}

/// Where a file was imported before.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    /// The org file.
    pub path: String,
    /// The heading's line (0-based).
    pub line: usize,
    /// The heading's index in the file.
    pub heading: usize,
}

/// The SHA-256 of `bytes`, as lower-case hex.
#[must_use]
pub fn sha256(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(64);
    for b in Sha256::digest(bytes) {
        let _ = write!(out, "{b:02x}");
    }
    out
}

/// What a file gives search (S20 R7).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FileText {
    /// Its text; empty for a scan, a broken file, and anything that isn't
    /// a PDF or document (an email's body is its note).
    pub text: String,
    /// When it has none only for want of an outside program: the programs
    /// that would read it (S25 R6).
    pub readers: Vec<String>,
}

/// The text of a file named `name` with contents `bytes` (hash `sha`),
/// for search (S20 R7).
#[must_use]
pub fn file_text(name: &str, sha: &str, bytes: &[u8]) -> FileText {
    let ext = match Kind::of(name, bytes) {
        Kind::Pdf => "pdf".to_string(),
        Kind::Document => name
            .rsplit_once('.')
            .map_or_else(String::new, |(_, e)| e.to_ascii_lowercase()),
        Kind::Email | Kind::Picture | Kind::Other => return FileText::default(),
    };
    let doc = read_document(&ext, sha, bytes);
    let readers: &[&str] = match doc.problem {
        Some(Problem::NeedsPandoc) => &["pandoc"],
        Some(Problem::NeedsDocTool) => &["antiword", "catdoc", "soffice", "libreoffice"],
        _ => &[],
    };
    FileText {
        text: doc.text,
        readers: readers.iter().map(|r| (*r).to_string()).collect(),
    }
}

impl Vault {
    /// The note that imported a file with hash `sha` (`:SHA256:`), if any.
    ///
    /// # Errors
    ///
    /// When the vault can't be listed.
    pub fn find_import(&self, sha: &str) -> std::io::Result<Option<Found>> {
        let needle = format!(":SHA256: {sha}");
        for f in self.list()?.files {
            let Ok((text, _)) = self.read(&f.path) else {
                continue;
            };
            if let Some(at) = text.find(&needle) {
                // The heading the drawer belongs to.
                let doc = blossom_core::Document::parse(text.clone(), self.keywords().clone());
                let heading = doc
                    .headings()
                    .iter()
                    .rposition(|h| h.spans.line.start <= at)
                    .unwrap_or(0);
                let start = doc.heading(heading).map_or(0, |h| h.spans.line.start);
                let line = text[..start].matches('\n').count();
                return Ok(Some(Found {
                    path: f.path,
                    line,
                    heading,
                }));
            }
        }
        Ok(None)
    }

    /// Stores `bytes` (a file named `name`) as an attachment of `org_file`
    /// (in `folder`) and builds its entry (S20 R1–R4). An email's own
    /// attachments are stored beside it.
    ///
    /// # Errors
    ///
    /// [`OpError::AlreadyImported`] when a note has imported the same bytes
    /// before; a write error.
    pub fn prepare_import(
        &self,
        org_file: &str,
        folder: &str,
        name: &str,
        bytes: &[u8],
        now: NaiveDateTime,
    ) -> Result<Prepared, OpError> {
        let sha = sha256(bytes);
        if let Some(found) = self
            .find_import(&sha)
            .map_err(|e| OpError::Write(e.into()))?
        {
            return Err(OpError::AlreadyImported {
                path: found.path,
                line: found.line,
                heading: found.heading,
            });
        }
        let kind = Kind::of(name, bytes);
        let ext = name
            .rsplit_once('.')
            .map(|(_, e)| e.to_ascii_lowercase())
            .filter(|e| !e.is_empty() && e.len() <= 8)
            .unwrap_or_else(|| "bin".to_string());
        let mut mail = (kind == Kind::Email).then(|| email::read(bytes)).flatten();
        let doc = match kind {
            Kind::Pdf | Kind::Document => read_document(&ext, &sha, bytes),
            Kind::Picture => Extracted {
                problem: Some(Problem::Picture),
                ..Extracted::default()
            },
            Kind::Email | Kind::Other => Extracted::default(),
        };
        let scan = scan_pages(kind, &doc);
        let (title, heading_title) = self.titles(name, mail.as_ref(), &doc);
        if let Some(m) = &mut mail {
            m.subject.clone_from(&heading_title);
        }
        let mut written = Vec::new();
        let result = (|| {
            let (path, link) = self.attach(
                org_file,
                folder,
                &format!("{}.{ext}", file_stem(&title)),
                bytes,
            )?;
            written.push(path);
            let source = Source {
                link,
                sha256: sha.clone(),
                imported: now,
            };
            let original = format!("[[file:{}][{}]]", source.link, name.replace(['[', ']'], ""));
            let entry = match &mail {
                Some(m) => {
                    let mut links = Vec::new();
                    for a in &m.attachments {
                        let (path, link) = self.attach(org_file, folder, &a.name, &a.bytes)?;
                        written.push(path);
                        links.push((a.name.clone(), link));
                    }
                    blossom_import::email_entry(m, &source, &links)
                }
                None => blossom_import::file_entry(
                    &heading_title,
                    &source,
                    doc.problem.map(Problem::note),
                ),
            };
            Ok::<(String, String), crate::WriteError>((entry, original))
        })();
        match result {
            Ok((entry, original)) => {
                let when = mail.as_ref().and_then(|m| m.date).unwrap_or(now);
                let fields = [
                    ("%:from", mail.as_ref().map_or("", |m| &m.from).to_string()),
                    ("%:to", mail.as_ref().map_or("", |m| &m.to).to_string()),
                    ("%:subject", heading_title.clone()),
                    ("%:date", Timestamp::inactive_at(when).format()),
                    ("%:file", name.to_string()),
                    ("%a", original),
                    ("%(body)", under_drawer(&entry).trim_end().to_string()),
                ]
                .map(|(k, v)| (k.to_string(), v))
                .to_vec();
                Ok(Prepared {
                    entry,
                    title: heading_title,
                    kind,
                    text: mail.map_or(doc.text, |m| mail_text(&m)),
                    problem: doc.problem,
                    sha256: sha,
                    scan,
                    written,
                    fields,
                })
            }
            Err(e) => {
                self.discard_import(&written);
                Err(OpError::Write(e))
            }
        }
    }

    /// An import's title (from the email, the document or the file's
    /// name), and the same as plain text for its heading, not a TODO
    /// keyword or tags (S25 R9). The file is named after the first.
    fn titles(&self, name: &str, mail: Option<&email::Email>, doc: &Extracted) -> (String, String) {
        let stem_of_name = name.rsplit_once('.').map_or(name, |(s, _)| s);
        let title = match (mail, &doc.title) {
            (Some(m), _) => m.subject.clone(),
            (None, Some(t)) => t.clone(),
            (None, None) => stem_of_name.trim().to_string(),
        };
        let keywords: Vec<&str> = self.keywords().all().collect();
        let plain = blossom_import::plain_title(&title, &keywords);
        (title, plain)
    }

    /// Removes files [`Vault::prepare_import`] stored, when the entry
    /// isn't filed after all. Files that are gone already are fine.
    pub fn discard_import(&self, written: &[String]) {
        for path in written {
            if let Ok(full) = self.full_path(path) {
                let _ = std::fs::remove_file(full);
            }
        }
    }
}

/// What OCR should read in a file of `kind` that gave `doc` (S20 R13).
fn scan_pages(kind: Kind, doc: &Extracted) -> Option<ScanPages> {
    match kind {
        Kind::Picture => Some(ScanPages::Picture),
        Kind::Pdf if !doc.pages_without_text.is_empty() => {
            Some(ScanPages::Pdf(doc.pages_without_text.clone()))
        }
        _ => None,
    }
}

/// An email as its summary's writer reads it: who, when, then the body
/// ("by Friday" says nothing without a date). Empty for one without text.
fn mail_text(m: &blossom_import::email::Email) -> String {
    if m.body.trim().is_empty() {
        return String::new();
    }
    let date = m.date.map(|d| d.format("%A, %Y-%m-%d").to_string());
    let mut out = String::new();
    for (label, v) in [
        ("From", m.from.as_str()),
        ("To", m.to.as_str()),
        ("Date", date.as_deref().unwrap_or_default()),
    ] {
        if !v.is_empty() {
            out.push_str(label);
            out.push_str(": ");
            out.push_str(v);
            out.push('\n');
        }
    }
    format!("{out}\n{}", m.body)
}

/// A document's text: read here, or for `.rtf` (and a `.doc` that can't
/// be read here, S25 R7) by an outside program from a copy in a folder of
/// its own, made fresh so nothing else can put a file in its place (S20
/// R2, R14).
fn read_document(ext: &str, sha: &str, bytes: &[u8]) -> Extracted {
    if ext != "rtf" {
        let (owned_ext, owned) = (ext.to_string(), bytes.to_vec());
        let read = within(crate::convert::LIMIT, move || {
            document::extract(&owned_ext, &owned)
        })
        .unwrap_or_else(|| Extracted {
            problem: Some(Problem::TooSlow),
            ..Extracted::default()
        });
        // A `.doc` from Word 95 or older: an outside program may read it.
        if ext != "doc" || read.problem != Some(Problem::Broken) {
            return read;
        }
    }
    let broken = Extracted {
        problem: Some(Problem::Broken),
        ..Extracted::default()
    };
    let dir = std::env::temp_dir().join(format!(
        "blossom-import-{}-{}",
        std::process::id(),
        &sha[..16]
    ));
    // `create_dir` fails when the folder is already there.
    if private_dir(&dir).is_err() {
        return broken;
    }
    let file = dir.join(format!("document.{ext}"));
    let doc = if std::fs::write(&file, bytes).is_ok() {
        crate::convert::outside(&file, ext)
    } else {
        broken
    };
    let _ = std::fs::remove_dir_all(&dir);
    doc
}

/// `work`'s result when it finishes within `limit` (S20 R16). It runs on
/// a thread of its own, which is left to finish in the background when it
/// takes longer: a file that makes a reader loop can't hold up the import.
fn within<T: Send + 'static>(
    limit: std::time::Duration,
    work: impl FnOnce() -> T + Send + 'static,
) -> Option<T> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::Builder::new()
        .name("read-document".into())
        .spawn(move || {
            let _ = tx.send(work());
        })
        .ok()?;
    rx.recv_timeout(limit).ok()
}

/// Makes `dir`, readable by this user only.
pub(crate) fn private_dir(dir: &std::path::Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt as _;
        std::fs::DirBuilder::new().mode(0o700).create(dir)
    }
    #[cfg(not(unix))]
    {
        std::fs::create_dir(dir)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use blossom_core::Keywords;
    use blossom_core::capture::Target;

    fn vault() -> (tempfile::TempDir, Vault) {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("inbox.org"), "* Old\n").unwrap();
        let v = Vault::open(dir.path(), Keywords::default(), &[]).unwrap();
        (dir, v)
    }

    fn now() -> NaiveDateTime {
        chrono::NaiveDate::from_ymd_opt(2026, 11, 30)
            .unwrap()
            .and_hms_opt(10, 15, 0)
            .unwrap()
    }

    const EML: &[u8] = b"From: Anna <anna@example.com>\r\nSubject: Seeds order\r\n\
Date: Fri, 27 Nov 2026 14:02:00 +0000\r\n\
Content-Type: multipart/mixed; boundary=b\r\n\r\n--b\r\n\
Content-Type: text/plain\r\n\r\nBeans and peas.\r\n--b\r\n\
Content-Type: text/csv; name=list.csv\r\nContent-Disposition: attachment\r\n\r\n\
beans,2\r\n--b--\r\n";

    #[test]
    fn slow_reading_is_given_up() {
        // S20 R16.
        use std::time::Duration;
        assert_eq!(within(Duration::from_secs(5), || 7), Some(7));
        let slow = within(Duration::from_millis(20), || {
            std::thread::sleep(Duration::from_millis(500));
            7
        });
        assert_eq!(slow, None);
        assert_eq!(
            Problem::TooSlow.note(),
            "No summary: the file took too long to read."
        );
    }

    #[test]
    fn an_import_template_gets_the_placeholders_and_the_drawer() {
        // S20 R10.
        let (_dir, v) = vault();
        let p = v
            .prepare_import("inbox.org", "attachments", "Seeds order.eml", EML, now())
            .unwrap();
        let e = p.with_template(
            "* %:subject (from %:from)\n%?%(summary)\n\nOriginal: %a, %:file\n%(body)\n",
            now(),
        );
        let drawer =
            &p.entry[p.entry.find(":PROPERTIES:").unwrap()..=p.entry.find(":END:").unwrap() + 4];
        assert!(
            e.text.starts_with(&format!(
                "* Seeds order (from Anna <anna@example.com>)\n{drawer}\n%(summary)\n\n\
                 Original: [[file:attachments/inbox/seeds-order.eml][Seeds order.eml]], Seeds order.eml\n\
                 Beans and peas."
            )),
            "{}",
            e.text
        );
        assert!(
            e.text
                .contains("- [[file:attachments/inbox/list.csv][list.csv]]")
        );
        // The cursor (%?) is still just before the mark.
        assert!(e.text[e.cursor..].starts_with("%(summary)"));
        // No heading in the template: the first line gets the drawer.
        let e = p.with_template("%:subject", now());
        assert!(
            e.text.starts_with("Seeds order\n:PROPERTIES:\n"),
            "{}",
            e.text
        );
        // S25 R10: a template's own drawer gets the import's properties.
        let e = p.with_template("* %:subject\n:PROPERTIES:\n:CREATED: x\n:END:\n%?", now());
        assert_eq!(e.text.matches(":PROPERTIES:").count(), 1, "{}", e.text);
        assert!(
            e.text.starts_with("* Seeds order\n:PROPERTIES:\n:FROM: "),
            "{}",
            e.text
        );
        assert!(
            e.text
                .contains(":IMPORTED: [2026-11-30 Mon 10:15]\n:CREATED: x\n:END:\n")
        );
        assert_eq!(e.cursor, e.text.len());
    }

    #[test]
    fn a_subject_is_not_a_task() {
        // S25 R9: Keywords::default() has TODO; the file keeps its name.
        let (_dir, v) = vault();
        let eml = b"Subject: TODO list for the move :home:\r\n\r\nBoxes.\r\n";
        let p = v
            .prepare_import("inbox.org", "attachments", "a.eml", eml, now())
            .unwrap();
        assert!(
            p.entry.starts_with("* =TODO= list for the move =:home:=\n"),
            "{}",
            p.entry
        );
        assert_eq!(
            p.written[0],
            "attachments/inbox/todo-list-for-the-move-home.eml"
        );
    }

    #[test]
    fn an_email_is_stored_and_filed_once() {
        // S20 R1, R4.
        let (dir, v) = vault();
        let p = v
            .prepare_import("inbox.org", "attachments", "Seeds order.eml", EML, now())
            .unwrap();
        assert_eq!(p.title, "Seeds order");
        assert_eq!(
            p.written,
            [
                "attachments/inbox/seeds-order.eml",
                "attachments/inbox/list.csv"
            ]
        );
        assert_eq!(
            std::fs::read(dir.path().join("attachments/inbox/seeds-order.eml")).unwrap(),
            EML
        );
        assert!(
            p.entry
                .starts_with("* Seeds order\n:PROPERTIES:\n:FROM: Anna <anna@example.com>\n")
        );
        assert!(
            p.entry
                .contains(":SOURCE: [[file:attachments/inbox/seeds-order.eml]]\n")
        );
        assert!(p.entry.contains("Beans and peas.\n"));
        assert!(
            p.entry
                .contains("- [[file:attachments/inbox/list.csv][list.csv]]\n")
        );
        v.capture("inbox.org", &Target::Bottom, &p.entry, now().date())
            .unwrap();
        // The same bytes again: the note is found, nothing is copied.
        let again = v.prepare_import("inbox.org", "attachments", "copy.eml", EML, now());
        assert!(
            matches!(&again, Err(OpError::AlreadyImported { path, line: 1, heading: 1 }) if path == "inbox.org"),
            "{again:?}"
        );
        assert!(
            !dir.path()
                .join("attachments/inbox/seeds-order-1.eml")
                .exists()
        );
    }

    #[test]
    fn other_files_and_discarding() {
        let (dir, v) = vault();
        let p = v
            .prepare_import(
                "inbox.org",
                "attachments",
                "Scan 0001.PDF",
                b"%PDF-1.4 x",
                now(),
            )
            .unwrap();
        assert_eq!(p.kind, Kind::Pdf);
        assert_eq!(p.written, ["attachments/inbox/scan-0001.pdf"]);
        assert!(p.entry.starts_with("* Scan 0001\n:PROPERTIES:\n:SOURCE: "));
        v.discard_import(&p.written);
        assert!(!dir.path().join("attachments/inbox/scan-0001.pdf").exists());
        // Not filed, so importing it again works.
        assert!(
            v.prepare_import(
                "inbox.org",
                "attachments",
                "Scan 0001.PDF",
                b"%PDF-1.4 x",
                now()
            )
            .is_ok()
        );
    }

    #[test]
    fn a_document_is_named_after_its_own_title() {
        // S20 R2, R3, R16: a broken PDF says so in its note.
        let (_dir, v) = vault();
        let p = v
            .prepare_import("inbox.org", "attachments", "scan.pdf", b"%PDF-1.4 x", now())
            .unwrap();
        assert_eq!(p.problem, Some(Problem::Broken));
        assert!(p.entry.contains(Problem::Broken.note()), "{}", p.entry);
        // R14: an .rtf through pandoc, where it is installed.
        if crate::convert::find("pandoc").is_none() {
            return;
        }
        let rtf = br"{\rtf1\ansi {\b Seed order}\par Beans and peas.\par}";
        let p = v
            .prepare_import("inbox.org", "attachments", "Document1.rtf", rtf, now())
            .unwrap();
        assert_eq!(p.kind, Kind::Document);
        assert_eq!(p.title, "Seed order");
        assert_eq!(p.written, ["attachments/inbox/seed-order.rtf"]);
        assert_eq!(p.text, "Seed order\n\nBeans and peas.");
        assert_eq!(p.problem, None);
        assert!(p.entry.starts_with("* Seed order\n"), "{}", p.entry);
    }
}
