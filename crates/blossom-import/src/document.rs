//! The text and title of a document (S20 R2, R3, R12): PDF through
//! `lopdf`, DOCX and ODT by reading their XML, Word 97–2003 `.doc` in
//! [`crate::doc`] (S25 R7). Only the words matter, not the layout. `.rtf`,
//! and a `.doc` that can't be read here, need an outside program, which
//! `blossom-vault` runs; [`tidy`] cleans what it gives.

use std::io::Read as _;
use std::panic::{AssertUnwindSafe, catch_unwind};

use quick_xml::events::Event;

/// At most this many PDF pages are read (S20 R16).
pub const MAX_PAGES: usize = 500;
/// At most this much text is kept from one document.
pub const MAX_TEXT: usize = 2 * 1024 * 1024;
/// At most this many bytes are unpacked from one part of a DOCX or ODT.
const MAX_PART: u64 = 64 * 1024 * 1024;

/// Why a document has no text, or only some of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Problem {
    /// It can't be read: damaged, or not what its name says.
    Broken,
    /// It is locked with a password.
    Locked,
    /// Its pages are pictures (a scan) and need OCR.
    Scanned,
    /// It is a picture, and its text needs OCR (S20 R13).
    Picture,
    /// Longer than [`MAX_PAGES`]: only the first pages were read.
    TooLong,
    /// A `.doc` file Blossom can't read itself (Word 95 or older), and
    /// none of antiword, catdoc or `LibreOffice` is installed (S25 R7).
    NeedsDocTool,
    /// A `.doc` file that neither Blossom nor the installed programs
    /// could read (S25 R7).
    DocUnreadable,
    /// An `.rtf` file, and pandoc isn't installed.
    NeedsPandoc,
    /// Reading it took longer than the time limit (S20 R16).
    TooSlow,
}

impl Problem {
    /// The line the note shows about it (S20 R14, R16). When Blossom can't
    /// read a file, it says how to get one it can (S25 R7).
    #[must_use]
    pub fn note(self) -> &'static str {
        match self {
            Problem::Broken => "No summary: the file couldn't be read.",
            Problem::Locked => {
                "No summary: the file is locked with a password. Open it, save a copy \
                 without the password, and import that instead."
            }
            Problem::Scanned => "No summary: the pages are scanned pictures with no text.",
            Problem::Picture => "No summary: it is a picture with no text.",
            Problem::TooLong => "Only the first 500 pages were read.",
            Problem::NeedsDocTool => NEEDS_DOC_TOOL,
            Problem::DocUnreadable => {
                "No summary: Blossom couldn't read this .doc file. If it opens in Word or \
                 LibreOffice, save it as .docx there and import that instead."
            }
            Problem::NeedsPandoc => NEEDS_PANDOC,
            Problem::TooSlow => "No summary: the file took too long to read.",
        }
    }
}

/// The note for a `.doc` Blossom can't read, on this system (S25 R7).
const NEEDS_DOC_TOOL: &str = if cfg!(target_os = "macos") {
    "No summary: Blossom couldn't read this .doc file; it may be from Word 95 or older. \
     Open it in Word, Pages or LibreOffice, save it as .docx, and import that instead. \
     Or install antiword (brew install antiword) and search finds its words too."
} else if cfg!(windows) {
    "No summary: Blossom couldn't read this .doc file; it may be from Word 95 or older. \
     Open it in Word or LibreOffice, save it as .docx, and import that instead. \
     Or install LibreOffice and search finds its words too."
} else {
    "No summary: Blossom couldn't read this .doc file; it may be from Word 95 or older. \
     Open it in LibreOffice or Word, save it as .docx, and import that instead. \
     Or install antiword from your package manager and search finds its words too."
};

/// The note for an `.rtf` without pandoc, on this system (S20 R14, S25 R7).
const NEEDS_PANDOC: &str = if cfg!(target_os = "macos") {
    "No summary: install pandoc (brew install pandoc) to read .rtf files. \
     Or open it in TextEdit, Word or LibreOffice, save it as .docx, and import that instead."
} else if cfg!(windows) {
    "No summary: install pandoc (pandoc.org) to read .rtf files. \
     Or open it in Word or LibreOffice, save it as .docx, and import that instead."
} else {
    "No summary: install pandoc from your package manager to read .rtf files. \
     Or open it in LibreOffice or Word, save it as .docx, and import that instead."
};

/// What a document holds.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Extracted {
    /// Its own title (metadata, the first heading or the first line).
    pub title: Option<String>,
    /// Its text, tidied: one blank line at most between paragraphs.
    pub text: String,
    /// How many pages (PDF only).
    pub pages: usize,
    /// The 1-based PDF pages with no text: scans, for OCR.
    pub pages_without_text: Vec<u32>,
    /// What went wrong, if anything.
    pub problem: Option<Problem>,
}

impl Extracted {
    fn failed(problem: Problem) -> Extracted {
        Extracted {
            problem: Some(problem),
            ..Extracted::default()
        }
    }
}

/// The text of a document whose name ends in `ext` (lower case). `.rtf`
/// gives nothing here: it needs an outside program. A broken file is
/// [`Problem::Broken`], never a panic.
#[must_use]
pub fn extract(ext: &str, bytes: &[u8]) -> Extracted {
    let read = || match ext {
        "docx" => docx(bytes),
        "odt" => odt(bytes),
        "doc" => crate::doc::read(bytes),
        "pdf" => pdf(bytes),
        _ if bytes.starts_with(b"%PDF-") => pdf(bytes),
        _ => Extracted::default(),
    };
    catch_unwind(AssertUnwindSafe(read)).unwrap_or_else(|_| Extracted::failed(Problem::Broken))
}

/// Text from an outside program, tidied, with the first line as its title.
#[must_use]
pub fn from_text(text: &str) -> Extracted {
    let text = tidy(text);
    Extracted {
        title: first_line(&text),
        text,
        ..Extracted::default()
    }
}

fn pdf(bytes: &[u8]) -> Extracted {
    let Ok(doc) = lopdf::Document::load_mem(bytes) else {
        return Extracted::failed(Problem::Broken);
    };
    if doc.is_encrypted() {
        return Extracted::failed(Problem::Locked);
    }
    let pages = doc.get_pages();
    let mut text = String::new();
    let mut without = Vec::new();
    for &n in pages.keys().take(MAX_PAGES) {
        let page = doc
            .extract_text_chunks_with_limit(&[n], 32 * 1024 * 1024)
            .into_iter()
            .filter_map(Result::ok)
            .collect::<String>();
        if page.chars().any(char::is_alphanumeric) {
            text.push_str(&page);
            text.push_str("\n\n");
        } else {
            without.push(n);
        }
        if text.len() > MAX_TEXT {
            break;
        }
    }
    let text = tidy(&text);
    let problem = if text.is_empty() && !pages.is_empty() {
        Some(Problem::Scanned)
    } else if pages.len() > MAX_PAGES {
        Some(Problem::TooLong)
    } else {
        None
    };
    let title = pdf_title(&doc).or_else(|| first_line(&text));
    Extracted {
        title,
        text,
        pages: pages.len(),
        pages_without_text: without,
        problem,
    }
}

/// The PDF's `/Title`, unless it is one a program made up.
fn pdf_title(doc: &lopdf::Document) -> Option<String> {
    let info = doc.trailer.get(b"Info").ok()?;
    let (_, info) = doc.dereference(info).ok()?;
    let title = info.as_dict().ok()?.get(b"Title").ok()?;
    let (_, title) = doc.dereference(title).ok()?;
    let title = lopdf::decode_text_string(title).ok()?;
    good_title(&title)
}

/// `title` cleaned, or `None` for a made-up one: empty, `Untitled`,
/// `Microsoft Word - report.docx`, a file name.
fn good_title(title: &str) -> Option<String> {
    let t = title.split_whitespace().collect::<Vec<_>>().join(" ");
    let lower = t.to_lowercase();
    let made_up = t.chars().filter(|c| c.is_alphabetic()).count() < 2
        || lower.starts_with("untitled")
        || lower.starts_with("microsoft ")
        || lower.starts_with("document")
        || [".doc", ".docx", ".odt", ".pdf", ".rtf", ".tex", ".tmp"]
            .iter()
            .any(|e| lower.ends_with(e));
    (!made_up && t.chars().count() <= 200).then_some(t)
}

/// The first line that could be a title: some letters, not too long.
fn first_line(text: &str) -> Option<String> {
    text.lines()
        .map(str::trim)
        .find(|l| l.chars().filter(|c| c.is_alphabetic()).count() >= 2)
        .filter(|l| l.chars().count() <= 120)
        .and_then(good_title)
}

/// One part of a zip (DOCX, ODT) as text, at most [`MAX_PART`] bytes.
fn part(zip: &mut zip::ZipArchive<std::io::Cursor<&[u8]>>, name: &str) -> Option<String> {
    let file = zip.by_name(name).ok()?;
    let mut bytes = Vec::new();
    file.take(MAX_PART).read_to_end(&mut bytes).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// A DOCX's or ODT's `dc:title`, in `xml` (its core or meta part).
fn dc_title(xml: &str) -> Option<String> {
    let mut reader = quick_xml::Reader::from_str(xml);
    let mut inside = false;
    let mut title = String::new();
    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) if e.name().as_ref() == "dc:title" => inside = true,
            Ok(Event::End(e)) if e.name().as_ref() == "dc:title" => break,
            Ok(Event::Text(t)) if inside => title.push_str(&t.xml10_content()),
            Ok(Event::GeneralRef(r)) if inside => title.push_str(&entity(r.as_ref())),
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    good_title(&title)
}

/// The text an XML entity reference (`amp`, `#x41`) stands for.
fn entity(name: &str) -> String {
    let c = match name {
        "amp" => Some('&'),
        "lt" => Some('<'),
        "gt" => Some('>'),
        "quot" => Some('"'),
        "apos" => Some('\''),
        n => n
            .strip_prefix("#x")
            .and_then(|h| u32::from_str_radix(h, 16).ok())
            .or_else(|| n.strip_prefix('#').and_then(|d| d.parse().ok()))
            .and_then(char::from_u32),
    };
    c.map_or_else(String::new, String::from)
}

/// How one kind of office XML marks its text.
struct Marks {
    /// The element holding text (`w:t`), or `None` when all text counts.
    text: Option<&'static str>,
    /// Elements that end a paragraph.
    paragraph: &'static [&'static str],
    /// Elements that are a heading (the title, when no metadata gives one).
    heading: &'static str,
    /// Elements that are a tab.
    tab: &'static [&'static str],
    /// Elements that are a line break.
    line: &'static [&'static str],
    /// Elements that are a space.
    space: &'static str,
    /// Elements whose text is skipped (comments, deleted text).
    skip: &'static [&'static str],
}

const WORD: Marks = Marks {
    text: Some("w:t"),
    paragraph: &["w:p"],
    heading: "",
    tab: &["w:tab"],
    line: &["w:br", "w:cr"],
    space: "",
    skip: &["w:del", "w:instrText"],
};

const OPEN: Marks = Marks {
    text: None,
    paragraph: &["text:p", "text:h"],
    heading: "text:h",
    tab: &["text:tab"],
    line: &["text:line-break"],
    space: "text:s",
    skip: &[
        "office:annotation",
        "text:tracked-changes",
        "text:note-citation",
    ],
};

/// The text of an office XML part, and its first heading.
fn office_text(xml: &str, marks: &Marks) -> (String, Option<String>) {
    let mut reader = quick_xml::Reader::from_str(xml);
    let mut out = String::new();
    let mut para = String::new();
    let mut heading: Option<String> = None;
    let mut is_heading = false;
    let mut in_text = marks.text.is_none();
    let mut skipping = 0usize;
    let mut end_para = |para: &mut String, out: &mut String, is_heading: bool| {
        let p = para.trim();
        if !p.is_empty() {
            if is_heading && heading.is_none() {
                heading = Some(p.to_string());
            }
            out.push_str(p);
            out.push('\n');
        }
        para.clear();
    };
    loop {
        let event = match reader.read_event() {
            Ok(Event::Eof) | Err(_) => break,
            Ok(e) => e,
        };
        match event {
            Event::Start(e) => {
                let name = e.name();
                let name = name.as_ref();
                if marks.skip.contains(&name) {
                    skipping += 1;
                } else if marks.text == Some(name) {
                    in_text = true;
                } else if name == marks.heading || (name == "w:pStyle" && word_heading(&e)) {
                    is_heading = true;
                }
            }
            Event::Empty(e) => {
                let name = e.name();
                let name = name.as_ref();
                if skipping > 0 {
                } else if marks.tab.contains(&name) {
                    para.push('\t');
                } else if marks.line.contains(&name) {
                    para.push('\n');
                } else if name == marks.space {
                    let n = e
                        .try_get_attribute("text:c")
                        .ok()
                        .flatten()
                        .and_then(|a| a.value.parse().ok())
                        .unwrap_or(1usize);
                    para.push_str(&" ".repeat(n.min(16)));
                } else if name == "w:pStyle" && word_heading(&e) {
                    is_heading = true;
                } else if marks.paragraph.contains(&name) {
                    end_para(&mut para, &mut out, false);
                }
            }
            Event::End(e) => {
                let name = e.name();
                let name = name.as_ref();
                if marks.skip.contains(&name) {
                    skipping = skipping.saturating_sub(1);
                } else if marks.text == Some(name) {
                    in_text = false;
                } else if marks.paragraph.contains(&name) {
                    end_para(&mut para, &mut out, is_heading);
                    is_heading = false;
                }
            }
            Event::Text(t) if in_text && skipping == 0 => {
                para.push_str(&t.xml10_content());
            }
            Event::GeneralRef(r) if in_text && skipping == 0 => {
                para.push_str(&entity(r.as_ref()));
            }
            _ => {}
        }
        if out.len() > MAX_TEXT {
            break;
        }
    }
    end_para(&mut para, &mut out, is_heading);
    (out, heading)
}

/// Whether a `w:pStyle` names a title or first-level heading style.
fn word_heading(e: &quick_xml::events::BytesStart<'_>) -> bool {
    e.try_get_attribute("w:val")
        .ok()
        .flatten()
        .is_some_and(|a| {
            let v = a.value.to_ascii_lowercase();
            v == "title" || v == "heading1"
        })
}

fn docx(bytes: &[u8]) -> Extracted {
    office(bytes, "word/document.xml", "docProps/core.xml", &WORD)
}

fn odt(bytes: &[u8]) -> Extracted {
    office(bytes, "content.xml", "meta.xml", &OPEN)
}

fn office(bytes: &[u8], body: &str, meta: &str, marks: &Marks) -> Extracted {
    let Ok(mut zip) = zip::ZipArchive::new(std::io::Cursor::new(bytes)) else {
        return Extracted::failed(Problem::Broken);
    };
    let Some(xml) = part(&mut zip, body) else {
        return Extracted::failed(Problem::Broken);
    };
    let (text, heading) = office_text(&xml, marks);
    let text = tidy(&text);
    let title = part(&mut zip, meta)
        .and_then(|m| dc_title(&m))
        .or_else(|| heading.and_then(|h| good_title(&h)))
        .or_else(|| first_line(&text));
    Extracted {
        title,
        text,
        ..Extracted::default()
    }
}

/// Text with spaces squeezed, each line trimmed, at most one blank line
/// in a row, and at most [`MAX_TEXT`] bytes.
#[must_use]
pub fn tidy(text: &str) -> String {
    let mut out = String::new();
    let mut blank = false;
    for line in text.lines() {
        let line = line
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .replace('\u{0}', "");
        if line.is_empty() {
            blank = !out.is_empty();
            continue;
        }
        if !out.is_empty() {
            out.push_str(if blank { "\n\n" } else { "\n" });
        }
        blank = false;
        out.push_str(&line);
        if out.len() > MAX_TEXT {
            let mut cut = MAX_TEXT;
            while !out.is_char_boundary(cut) {
                cut -= 1;
            }
            out.truncate(cut);
            break;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write as _;

    fn zip_of(parts: &[(&str, &str)]) -> Vec<u8> {
        let mut buf = std::io::Cursor::new(Vec::new());
        let mut z = zip::ZipWriter::new(&mut buf);
        for (name, text) in parts {
            z.start_file(*name, zip::write::SimpleFileOptions::default())
                .unwrap();
            z.write_all(text.as_bytes()).unwrap();
        }
        z.finish().unwrap();
        buf.into_inner()
    }

    #[test]
    fn a_docx() {
        // S20 R2, R3.
        let body = r#"<w:document xmlns:w="x"><w:body>
<w:p><w:pPr><w:pStyle w:val="Title"/></w:pPr><w:r><w:t>Allotment</w:t></w:r><w:r><w:t xml:space="preserve"> rules</w:t></w:r></w:p>
<w:p><w:r><w:t>Plots &amp; paths</w:t><w:tab/><w:t>are shared.</w:t></w:r><w:del><w:r><w:t>gone</w:t></w:r></w:del></w:p>
<w:p/><w:p><w:r><w:t>Water</w:t><w:br/><w:t>after 6pm.</w:t></w:r></w:p>
</w:body></w:document>"#;
        let d = extract("docx", &zip_of(&[("word/document.xml", body)]));
        assert_eq!(d.title.as_deref(), Some("Allotment rules"));
        assert_eq!(
            d.text,
            "Allotment rules\nPlots & paths are shared.\nWater\nafter 6pm."
        );
        assert_eq!(d.problem, None);
        // The metadata title wins.
        let core = r#"<cp:coreProperties xmlns:dc="d"><dc:title>Rules 2026</dc:title></cp:coreProperties>"#;
        let d = extract(
            "docx",
            &zip_of(&[("word/document.xml", body), ("docProps/core.xml", core)]),
        );
        assert_eq!(d.title.as_deref(), Some("Rules 2026"));
    }

    #[test]
    fn an_odt() {
        let body = r#"<office:document-content><office:body><office:text>
<text:h text:outline-level="1">Seed  list</text:h>
<text:p>Beans<text:s text:c="3"/>peas<office:annotation><text:p>note</text:p></office:annotation></text:p>
<text:p>Carrots<text:line-break/>onions</text:p>
</office:text></office:body></office:document-content>"#;
        let d = extract("odt", &zip_of(&[("content.xml", body)]));
        assert_eq!(d.title.as_deref(), Some("Seed list"));
        assert_eq!(d.text, "Seed list\nBeans peas\nCarrots\nonions");
    }

    #[test]
    fn broken_files_and_titles() {
        // S20 R16.
        assert_eq!(
            extract("docx", b"PK not a zip").problem,
            Some(Problem::Broken)
        );
        assert_eq!(
            extract("pdf", b"%PDF-1.4 junk").problem,
            Some(Problem::Broken)
        );
        assert_eq!(extract("doc", b"\xd0\xcf").problem, Some(Problem::Broken));
        assert_eq!(extract("rtf", b"{\\rtf1}"), Extracted::default());
        assert_eq!(good_title("Microsoft Word - plan.docx"), None);
        assert_eq!(good_title("untitled"), None);
        assert_eq!(good_title("scan0001.pdf"), None);
        assert_eq!(
            good_title("  Invoice  2026-114 ").as_deref(),
            Some("Invoice 2026-114")
        );
        let t = from_text("\n\n  Minutes  of the meeting\n\n\n\nAll present.\n");
        assert_eq!(t.title.as_deref(), Some("Minutes of the meeting"));
        assert_eq!(t.text, "Minutes of the meeting\n\nAll present.");
    }

    /// A one-page PDF with `text` on it and `title` in its metadata.
    fn pdf_with(text: &str, title: Option<&str>) -> Vec<u8> {
        use lopdf::content::{Content, Operation};
        use lopdf::{Object, Stream, dictionary};
        let mut doc = lopdf::Document::with_version("1.5");
        let kids_parent = doc.new_object_id();
        let font_id = doc.add_object(dictionary! {
            "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica",
        });
        let resources_id = doc.add_object(dictionary! {
            "Font" => dictionary! { "F1" => font_id },
        });
        let mut ops = Vec::new();
        if !text.is_empty() {
            ops = vec![
                Operation::new("BT", vec![]),
                Operation::new("Tf", vec!["F1".into(), 12.into()]),
                Operation::new("Td", vec![100.into(), 600.into()]),
                Operation::new("Tj", vec![Object::string_literal(text)]),
                Operation::new("ET", vec![]),
            ];
        }
        let content = Content { operations: ops };
        let content_id = doc.add_object(Stream::new(dictionary! {}, content.encode().unwrap()));
        let page_id = doc.add_object(dictionary! {
            "Type" => "Page", "Parent" => kids_parent, "Contents" => content_id,
        });
        doc.objects.insert(
            kids_parent,
            Object::Dictionary(dictionary! {
                "Type" => "Pages", "Kids" => vec![page_id.into()], "Count" => 1,
                "Resources" => resources_id,
                "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()],
            }),
        );
        let catalog_id =
            doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => kids_parent });
        doc.trailer.set("Root", catalog_id);
        if let Some(t) = title {
            let info = doc.add_object(dictionary! { "Title" => Object::string_literal(t) });
            doc.trailer.set("Info", info);
        }
        let mut out = Vec::new();
        doc.save_to(&mut out).unwrap();
        out
    }

    #[test]
    fn a_pdf() {
        // S20 R3, R12.
        let d = extract("pdf", &pdf_with("Invoice 2026-114 from ACME GmbH", None));
        assert_eq!(d.text, "Invoice 2026-114 from ACME GmbH");
        assert_eq!(d.title.as_deref(), Some("Invoice 2026-114 from ACME GmbH"));
        assert_eq!((d.pages, d.problem), (1, None));
        let d = extract("pdf", &pdf_with("Hello there", Some("Quarterly report")));
        assert_eq!(d.title.as_deref(), Some("Quarterly report"));
        // A page with no text is a scan.
        let d = extract("pdf", &pdf_with("", Some("Microsoft Word - a.docx")));
        assert_eq!(d.problem, Some(Problem::Scanned));
        assert_eq!(d.pages_without_text, [1]);
        assert_eq!(d.title, None);
    }
}
