//! Reading emails and documents into Org entries for Blossom (S20). Like
//! `blossom-core`, this crate does no file I/O: it takes bytes and gives
//! text; `blossom-vault` stores the original and files the entry.

pub mod doc;
pub mod document;
pub mod email;
mod emphasis;
pub mod html;
pub mod scan;

use std::fmt::Write as _;

use chrono::NaiveDateTime;

/// A file inside another (an email's attachment).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Attachment {
    /// Its file name, as the sender gave it.
    pub name: String,
    /// Its bytes.
    pub bytes: Vec<u8>,
}

/// What kind of file is being imported, from its name and first bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// An email (`.eml`).
    Email,
    /// A PDF.
    Pdf,
    /// A Word, `OpenDocument` or RTF document.
    Document,
    /// A picture (`.png`, `.jpg`): its text needs OCR (S20 R13).
    Picture,
    /// Anything else: imported with its link and name only.
    Other,
}

impl Kind {
    /// The kind of the file `name` starting with `bytes`.
    #[must_use]
    pub fn of(name: &str, bytes: &[u8]) -> Kind {
        let ext = name
            .rsplit_once('.')
            .map_or_else(String::new, |(_, e)| e.to_ascii_lowercase());
        match ext.as_str() {
            "eml" => Kind::Email,
            "pdf" => Kind::Pdf,
            "docx" | "odt" | "doc" | "rtf" => Kind::Document,
            "png" | "jpg" | "jpeg" => Kind::Picture,
            _ if bytes.starts_with(b"%PDF-") => Kind::Pdf,
            _ => Kind::Other,
        }
    }
}

/// A heading's title as a file name stem: letters and digits (any
/// script), the rest as single dashes, lower case, at most 60 characters.
/// `Re: Q3 contract renewal` is `re-q3-contract-renewal`.
#[must_use]
pub fn file_stem(title: &str) -> String {
    let mut out = String::new();
    for c in title.chars() {
        if c.is_alphanumeric() {
            out.extend(c.to_lowercase());
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
        if out.chars().count() >= 60 {
            break;
        }
    }
    let out = out.trim_end_matches('-');
    if out.is_empty() {
        "imported".to_string()
    } else {
        out.to_string()
    }
}

/// An inactive Org timestamp, `[2026-11-30 Mon 10:15]`.
#[must_use]
pub fn stamp(t: NaiveDateTime) -> String {
    t.format("[%Y-%m-%d %a %H:%M]").to_string()
}

/// What every imported heading records (S20 R4).
#[derive(Clone, Debug)]
pub struct Source {
    /// The link to the stored original, relative to the org file.
    pub link: String,
    /// The original's SHA-256, hex.
    pub sha256: String,
    /// When it was imported.
    pub imported: NaiveDateTime,
}

/// The Org entry for `email` (S20 R1, R4): the subject as the heading,
/// who and when in its properties, the body, then links to its
/// attachments (`(name, link)`).
#[must_use]
pub fn email_entry(
    email: &email::Email,
    source: &Source,
    attachments: &[(String, String)],
) -> String {
    let mut props: Vec<(&str, String)> = Vec::new();
    if !email.from.is_empty() {
        props.push(("FROM", email.from.clone()));
    }
    if !email.to.is_empty() {
        props.push(("TO", email.to.clone()));
    }
    if let Some(d) = email.date {
        props.push(("DATE", stamp(d)));
    }
    if let Some(id) = &email.message_id {
        props.push(("MESSAGE_ID", format!("<{id}>")));
    }
    let mut out = heading(&email.subject, &props, source);
    if !email.body.is_empty() {
        out.push_str(&email.body);
        out.push('\n');
    }
    if !attachments.is_empty() {
        if !email.body.is_empty() {
            out.push('\n');
        }
        out.push_str("Attachments:\n");
        for (name, link) in attachments {
            let _ = writeln!(out, "- [[file:{link}][{}]]", name.replace(['[', ']'], ""));
        }
    }
    out
}

/// The entry for a file that isn't an email (S20 R2, R4): its title,
/// where it is, and `note` (why there is no summary) when there is one.
#[must_use]
pub fn file_entry(title: &str, source: &Source, note: Option<&str>) -> String {
    let mut out = heading(title, &[], source);
    if let Some(note) = note {
        out.push_str(note);
        out.push('\n');
    }
    out
}

/// Where an Import template puts the summary (S20 R10).
pub const SUMMARY_MARK: &str = "%(summary)";

/// `entry` with a summary (S20 R11): `summary` in place of
/// [`SUMMARY_MARK`] when the entry has it, else as a paragraph after the
/// first heading's property drawer (or its heading line, when the drawer
/// was removed), with a line under it when more follows (S36 R8); `tags`
/// are added to that heading's own. Left as it is
/// when it has no heading.
#[must_use]
pub fn with_summary(entry: &str, summary: &str, tags: &[String]) -> String {
    let mut lines: Vec<String> = entry.lines().map(String::from).collect();
    let Some(h) = lines.iter().position(|l| l.starts_with("* ")) else {
        return entry.to_string();
    };
    lines[h] = with_tags(&lines[h], tags);
    let summary = &never_a_heading(summary.trim());
    if entry.contains(SUMMARY_MARK) {
        let mut out = lines.join("\n").replacen(SUMMARY_MARK, summary, 1);
        out.push('\n');
        return out;
    }
    let mut at = h + 1;
    if lines.get(at).is_some_and(|l| l.trim() == ":PROPERTIES:")
        && let Some(end) = lines[at..].iter().position(|l| l.trim() == ":END:")
    {
        at += end + 1;
    }
    if !summary.is_empty() {
        let mut add = vec![summary.clone()];
        // A line between Blossom's words and the original's (S36 R8).
        if lines[at..].iter().any(|l| !l.trim().is_empty()) {
            add.extend(["", "-----", ""].map(String::from));
        }
        lines.splice(at..at, add);
    }
    let mut out = lines.join("\n");
    out.push('\n');
    out
}

/// `text` with a space before each line that would start a heading (a
/// model's `* point` bullets), as an email's body gets (S25 R4).
fn never_a_heading(text: &str) -> String {
    text.split('\n')
        .map(|l| {
            if html::makes_heading(l) {
                format!(" {l}")
            } else {
                l.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// `title` as a heading's title that Org reads as plain text (S25 R9): on
/// one line, and a first word that is one of `keywords` (or `COMMENT`), a
/// priority cookie (`[#A]`) or trailing tags (`:urgent:`) put in `=…=`,
/// so an email called "TODO list" isn't a task.
#[must_use]
pub fn plain_title(title: &str, keywords: &[&str]) -> String {
    let title = title.replace(['\n', '\r'], " ");
    let mut words: Vec<String> = title.split_whitespace().map(String::from).collect();
    let quote = |w: &mut String| *w = format!("={w}=");
    let is_cookie = |w: &str| w.len() == 4 && w.starts_with("[#") && w.ends_with(']');
    let mut at = 0;
    if words
        .first()
        .is_some_and(|w| w == "COMMENT" || keywords.contains(&w.as_str()))
    {
        quote(&mut words[0]);
        at = 1;
    }
    if words.get(at).is_some_and(|w| is_cookie(w)) {
        quote(&mut words[at]);
    }
    let n = words.len();
    if n > at
        && let Some(last) = words.last_mut()
        && last.len() > 2
        && last.starts_with(':')
        && last.ends_with(':')
        && !last.contains("::")
        && last[1..last.len() - 1]
            .split(':')
            .all(|t| t.chars().all(|c| c.is_alphanumeric() || "_@#%".contains(c)))
    {
        quote(last);
    }
    words.join(" ")
}

/// `entry` without [`SUMMARY_MARK`]s, when it is saved before its summary
/// came: a line that held only the mark goes too.
#[must_use]
pub fn without_summary_mark(entry: &str) -> String {
    if !entry.contains(SUMMARY_MARK) {
        return entry.to_string();
    }
    let mut out = String::new();
    for line in entry.split_inclusive('\n') {
        let kept = line.replace(SUMMARY_MARK, "");
        if kept.trim().is_empty() && !line.trim().is_empty() {
            continue;
        }
        out.push_str(&kept);
    }
    out
}

/// `entry` without the scan's note (S20 R13), once its text is read: the
/// first line that is exactly a [`document::Problem::Scanned`] or
/// [`document::Problem::Picture`] note goes.
#[must_use]
pub fn without_scan_note(entry: &str) -> String {
    use document::Problem;
    let notes = [Problem::Scanned, Problem::Picture].map(Problem::note);
    let mut out = String::with_capacity(entry.len());
    let mut dropped = false;
    for line in entry.split_inclusive('\n') {
        if !dropped && notes.contains(&line.trim_end_matches(['\n', '\r'])) {
            dropped = true;
            continue;
        }
        out.push_str(line);
    }
    out
}

/// A heading line with `tags` added after its own, each once.
fn with_tags(line: &str, tags: &[String]) -> String {
    let line = line.trim_end();
    let (title, own): (&str, Vec<&str>) = match line.rsplit_once(char::is_whitespace) {
        Some((t, last)) if last.len() > 2 && last.starts_with(':') && last.ends_with(':') => {
            (t.trim_end(), last.trim_matches(':').split(':').collect())
        }
        _ => (line, Vec::new()),
    };
    let mut all: Vec<&str> = own;
    for t in tags {
        if !t.is_empty() && !all.iter().any(|o| o.eq_ignore_ascii_case(t)) {
            all.push(t);
        }
    }
    if all.is_empty() {
        title.to_string()
    } else {
        format!("{title} :{}:", all.join(":"))
    }
}

/// `* title` with a property drawer: `props`, then the source's.
fn heading(title: &str, props: &[(&str, String)], source: &Source) -> String {
    let title = plain_title(title, &[]);
    let mut out = format!("* {title}\n:PROPERTIES:\n");
    let all = props.iter().map(|(k, v)| (*k, v.clone())).chain([
        ("SOURCE", format!("[[file:{}]]", source.link)),
        ("SHA256", source.sha256.clone()),
        ("IMPORTED", stamp(source.imported)),
    ]);
    for (k, v) in all {
        let _ = writeln!(out, ":{k}: {}", v.replace(['\n', '\r'], " "));
    }
    out.push_str(":END:\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(h: u32, m: u32) -> NaiveDateTime {
        chrono::NaiveDate::from_ymd_opt(2026, 11, 30)
            .unwrap()
            .and_hms_opt(h, m, 0)
            .unwrap()
    }

    #[test]
    fn the_scan_note_goes_once_read() {
        let note = document::Problem::Scanned.note();
        let entry = format!("* Scan\n:PROPERTIES:\n:END:\n{note}\nMine.\n");
        assert_eq!(
            without_scan_note(&entry),
            "* Scan\n:PROPERTIES:\n:END:\nMine.\n"
        );
        assert_eq!(without_scan_note("* A\nB\n"), "* A\nB\n");
    }

    #[test]
    fn a_summary_goes_under_the_drawer() {
        // S20 R11, R6.
        let tags: Vec<String> = ["finance", "work"].map(String::from).to_vec();
        let entry = "* Invoice 7\n:PROPERTIES:\n:SOURCE: [[file:a.pdf]]\n:END:\n";
        assert_eq!(
            with_summary(entry, "An invoice for hosting.", &tags),
            "* Invoice 7 :finance:work:\n:PROPERTIES:\n:SOURCE: [[file:a.pdf]]\n:END:\n\
             An invoice for hosting.\n"
        );
        // An email: above its body; the heading's own tags stay first.
        let email = "* Re: move :work:\n:PROPERTIES:\n:FROM: Tom\n:END:\nSaturday works.\n";
        assert_eq!(
            with_summary(email, "Tom agrees to Saturday.", &tags),
            "* Re: move :work:finance:\n:PROPERTIES:\n:FROM: Tom\n:END:\n\
             Tom agrees to Saturday.\n\n-----\n\nSaturday works.\n"
        );
        // Edited: text above the heading, the drawer gone.
        let edited = "#+title: x\n* Seeds\nMy own words.\n";
        assert_eq!(
            with_summary(edited, "A seed order.", &[]),
            "#+title: x\n* Seeds\nA seed order.\n\n-----\n\nMy own words.\n"
        );
        // An Import template's mark: the summary goes there.
        let marked = "* Seeds\n:PROPERTIES:\n:END:\n%(summary)\n\nFrom Tom\n";
        assert_eq!(
            with_summary(marked, "A seed order.", &tags),
            "* Seeds :finance:work:\n:PROPERTIES:\n:END:\nA seed order.\n\nFrom Tom\n"
        );
        // Saved before it came: the mark goes, and its empty line.
        assert_eq!(
            without_summary_mark(marked),
            "* Seeds\n:PROPERTIES:\n:END:\n\nFrom Tom\n"
        );
        assert_eq!(
            without_summary_mark("* A\nSee %(summary) here\n"),
            "* A\nSee  here\n"
        );
        // No heading: nothing to do.
        assert_eq!(with_summary("just text\n", "S.", &tags), "just text\n");
    }

    #[test]
    fn a_summary_never_starts_a_heading() {
        // S25 R4: a model's bullets, under the drawer or at the mark.
        let entry = "* Invoice\n:PROPERTIES:\n:END:\nBody.\n";
        assert_eq!(
            with_summary(entry, "* Invoice from ACME * Due 30 Nov", &[]),
            "* Invoice\n:PROPERTIES:\n:END:\n * Invoice from ACME * Due 30 Nov\n\n-----\n\nBody.\n"
        );
        let marked = "* Seeds\n%(summary)\n";
        assert_eq!(with_summary(marked, "** a\nb", &[]), "* Seeds\n ** a\nb\n");
    }

    #[test]
    fn a_title_is_plain_text() {
        // S25 R9.
        let kw = ["TODO", "DONE"];
        assert_eq!(
            plain_title("TODO list for the move", &kw),
            "=TODO= list for the move"
        );
        assert_eq!(plain_title("TODO [#A] now", &kw), "=TODO= =[#A]= now");
        assert_eq!(plain_title("[#B] call", &kw), "=[#B]= call");
        assert_eq!(plain_title("Status :urgent:", &kw), "Status =:urgent:=");
        assert_eq!(
            plain_title("COMMENT on the plan", &kw),
            "=COMMENT= on the plan"
        );
        assert_eq!(
            plain_title("Todo list\nand  more", &kw),
            "Todo list and more"
        );
        assert_eq!(plain_title("Re: plan", &kw), "Re: plan");
        assert_eq!(plain_title(":x: y", &kw), ":x: y");
        assert_eq!(plain_title("TODO", &kw), "=TODO=");
        assert_eq!(plain_title("", &kw), "");
    }

    #[test]
    fn kinds_and_names() {
        assert_eq!(Kind::of("Re: hello.EML", b""), Kind::Email);
        assert_eq!(Kind::of("scan0001", b"%PDF-1.7"), Kind::Pdf);
        assert_eq!(Kind::of("a.docx", b"PK"), Kind::Document);
        assert_eq!(Kind::of("photo.jpg", b""), Kind::Picture);
        assert_eq!(Kind::of("notes.txt", b""), Kind::Other);
        assert_eq!(
            file_stem("Re: Q3 contract renewal"),
            "re-q3-contract-renewal"
        );
        assert_eq!(
            file_stem("Счёт №114 — ООО «Ромашка»"),
            "счёт-114-ооо-ромашка"
        );
        assert_eq!(file_stem("!!!"), "imported");
        assert_eq!(file_stem(&"a".repeat(100)).len(), 60);
        assert_eq!(stamp(at(10, 15)), "[2026-11-30 Mon 10:15]");
    }

    #[test]
    fn an_email_entry() {
        // S20 R1, R4.
        let e = email::Email {
            subject: "Re: Q3 contract renewal".into(),
            from: "Anna <anna@example.com>".into(),
            to: "Sergio <s@example.com>".into(),
            date: Some(at(14, 2)),
            message_id: Some("CA+abc@x".into()),
            body: "Hi,\n\nsee attached.".into(),
            attachments: Vec::new(),
        };
        let source = Source {
            link: "attachments/inbox/re-q3-contract-renewal.eml".into(),
            sha256: "9f2c".into(),
            imported: at(10, 15),
        };
        let entry = email_entry(
            &e,
            &source,
            &[(
                "contract [v2].pdf".into(),
                "attachments/inbox/contract-v2.pdf".into(),
            )],
        );
        assert_eq!(
            entry,
            "* Re: Q3 contract renewal\n:PROPERTIES:\n\
             :FROM: Anna <anna@example.com>\n:TO: Sergio <s@example.com>\n\
             :DATE: [2026-11-30 Mon 14:02]\n:MESSAGE_ID: <CA+abc@x>\n\
             :SOURCE: [[file:attachments/inbox/re-q3-contract-renewal.eml]]\n\
             :SHA256: 9f2c\n:IMPORTED: [2026-11-30 Mon 10:15]\n:END:\n\
             Hi,\n\nsee attached.\n\nAttachments:\n\
             - [[file:attachments/inbox/contract-v2.pdf][contract v2.pdf]]\n"
        );
    }
}
