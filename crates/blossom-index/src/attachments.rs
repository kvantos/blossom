//! The text of imported files, for search (S20 R7). A heading that
//! imported a file (`:SHA256:`) gets the text of its `SOURCE` and of the
//! documents its body links to (an email's attachments). Each is read from
//! the original once and cached under `<index dir>/text/` (S25 R5, R6):
//!
//! - `<key>.txt`: the text the file's own reader found;
//! - `<key>.none`: the file has none (a scan, an email, a broken file),
//!   with the programs that could read it, one per line, so it is read
//!   again once one of them is installed;
//! - `<sha256>.ocr.txt`: what OCR read in its scanned pages, written by
//!   the import (S20 R13) and added after the file's own text.
//!
//! `<key>` is the heading's `:SHA256:` for its `SOURCE`, so a synced file
//! isn't read and hashed again, and for other links a hash of the file's
//! path, size and time.

use std::fs;
use std::path::{Path, PathBuf};

use blossom_core::Document;
use blossom_vault::Vault;

use crate::record::NoteRecord;

/// The cache's folder under the index folder.
pub(crate) const TEXT_DIR: &str = "text";
/// Marks the cache as laid out as above (S25 R5).
const LAYOUT: &str = "layout-2";
/// Most text kept per heading, in bytes.
pub(crate) const MAX_TEXT: usize = 256 * 1024;
/// Larger files are skipped, as at import (S20 R16).
const MAX_FILE: u64 = 100 * 1024 * 1024;

/// Where OCR keeps the text it read in the file with hash `sha256`, for an
/// index in `index_dir` (S20 R13, S25 R5).
#[must_use]
pub fn ocr_text_path(index_dir: &Path, sha256: &str) -> PathBuf {
    index_dir.join(TEXT_DIR).join(format!("{sha256}.ocr.txt"))
}

/// Moves a cache from before S25 aside: there OCR wrote `<sha>.txt` in place
/// of a PDF's own text. Each old file becomes `<sha>.old`, sorted out when
/// it is next used ([`file_text`]).
pub(crate) fn upgrade(index_dir: &Path) {
    let dir = index_dir.join(TEXT_DIR);
    if !dir.is_dir() || dir.join(LAYOUT).exists() {
        let _ = fs::create_dir_all(&dir).and_then(|()| fs::write(dir.join(LAYOUT), ""));
        return;
    }
    if let Ok(entries) = fs::read_dir(&dir) {
        for e in entries.flatten() {
            let path = e.path();
            let text = path.extension().is_some_and(|x| x == "txt");
            let ocr = Path::new(&e.file_name())
                .file_stem()
                .and_then(|s| Path::new(s).extension())
                .is_some_and(|x| x == "ocr");
            if text && !ocr {
                let _ = fs::rename(&path, path.with_extension("old"));
            }
        }
    }
    let _ = fs::write(dir.join(LAYOUT), "");
}

/// Fills `attachment_text` in the records of `doc` (vault-relative `path`)
/// that imported a file. `cache` is the index folder, `None` for none.
pub(crate) fn fill(
    vault: &Vault,
    cache: Option<&Path>,
    path: &str,
    doc: &Document,
    recs: &mut [NoteRecord],
) {
    for r in recs.iter_mut().filter(|r| !r.is_intro()) {
        let Some(h) = doc.headings().get(r.heading) else {
            continue;
        };
        let Some(sha) = h.property("SHA256") else {
            continue;
        };
        let sha = Some(sha.trim()).filter(|s| is_sha256(s));
        let source = h.property("SOURCE").map_or_else(Vec::new, file_links);
        let mut links: Vec<(String, Option<&str>)> = source.into_iter().map(|l| (l, sha)).collect();
        for l in file_links(doc.body_text(r.heading)) {
            if !links.iter().any(|(o, _)| *o == l) {
                links.push((l, None));
            }
        }
        let mut text = String::new();
        for (link, sha) in links {
            let Some(t) = file_text(vault, cache, path, &link, sha) else {
                continue;
            };
            let t = t.trim();
            if t.is_empty() {
                continue;
            }
            if !text.is_empty() {
                text.push_str("\n\n");
            }
            text.push_str(t);
            if text.len() >= MAX_TEXT {
                break;
            }
        }
        r.attachment_text = cut(text, MAX_TEXT);
    }
}

fn is_sha256(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

/// `text` cut to at most `max` bytes, on a character boundary.
fn cut(mut text: String, max: usize) -> String {
    if text.len() > max {
        let mut end = max;
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        text.truncate(end);
    }
    text
}

/// The targets of the `[[file:…]]` links in `s`.
fn file_links(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = s;
    while let Some(i) = rest.find("[[file:") {
        rest = &rest[i + "[[file:".len()..];
        let end = rest.find(']').unwrap_or(rest.len());
        let target = rest[..end].trim();
        // `file:a.pdf::12` points into the file.
        let target = target.split_once("::").map_or(target, |(t, _)| t);
        if !target.is_empty() {
            out.push(target.to_string());
        }
        rest = &rest[end..];
    }
    out
}

/// The text of the file `link` (written in `org_file`) points to: its own
/// text and what OCR read in it. From the cache when it is there, else
/// read and cached (S25 R6). `sha`, when known, is the file's
/// `:SHA256:`. `None` for a file outside the vault or a missing or too
/// large one.
fn file_text(
    vault: &Vault,
    cache: Option<&Path>,
    org_file: &str,
    link: &str,
    sha: Option<&str>,
) -> Option<String> {
    let full = vault.resolve_link(org_file, link);
    // Only the vault's own files: a note can't pull others into the index.
    let rel = vault.relative_path(&full)?;
    let meta = fs::metadata(&full).ok()?;
    if !meta.is_file() || meta.len() > MAX_FILE {
        return None;
    }
    let key = sha.map_or_else(
        || {
            let when = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map_or(0, |d| d.as_nanos());
            format!(
                "f-{}",
                &blossom_vault::sha256(format!("{rel}\0{}\0{when}", meta.len()).as_bytes())[..32]
            )
        },
        str::to_string,
    );
    let dir = cache.map(|c| c.join(TEXT_DIR));
    let own = if let Some(text) = dir.as_deref().and_then(|d| cached(d, &key)) {
        text
    } else {
        let bytes = fs::read(&full).ok()?;
        let name = full.file_name()?.to_string_lossy().into_owned();
        let sha = sha.map_or_else(|| blossom_vault::sha256(&bytes), str::to_string);
        let found = blossom_vault::file_text(&name, &sha, &bytes);
        if let Some(d) = &dir {
            keep(d, &key, &found);
        }
        found.text
    };
    let ocr = sha
        .zip(cache)
        .and_then(|(s, c)| fs::read_to_string(ocr_text_path(c, s)).ok())
        .unwrap_or_default();
    Some(match (own.trim().is_empty(), ocr.trim().is_empty()) {
        (_, true) => own,
        (true, false) => ocr,
        (false, false) => format!("{}\n\n{}", own.trim_end(), ocr.trim()),
    })
}

/// The cached text for `key` in `dir`: `Some("")` when the file has
/// none and no program that could read it has been installed since.
fn cached(dir: &Path, key: &str) -> Option<String> {
    if let Ok(text) = fs::read_to_string(dir.join(format!("{key}.txt"))) {
        return Some(text);
    }
    let none = fs::read_to_string(dir.join(format!("{key}.none"))).ok()?;
    let installed = none
        .lines()
        .map(str::trim)
        .any(|p| !p.is_empty() && blossom_vault::convert::find(p).is_some());
    (!installed).then(String::new)
}

/// Writes what reading the file for `key` found, whole then renamed so a
/// half-written file is never read. A cache from before S25 (`.old`) held
/// either this text or OCR's: OCR's when it differs, so it moves to the
/// OCR file.
fn keep(dir: &Path, key: &str, found: &blossom_vault::FileText) {
    if fs::create_dir_all(dir).is_err() {
        return;
    }
    let old = dir.join(format!("{key}.old"));
    if let Ok(was) = fs::read_to_string(&old) {
        if was.trim() != found.text.trim() && !was.trim().is_empty() {
            let _ = fs::rename(&old, dir.join(format!("{key}.ocr.txt")));
        } else {
            let _ = fs::remove_file(&old);
        }
    }
    let (name, body) = if found.text.trim().is_empty() {
        (format!("{key}.none"), found.readers.join("\n"))
    } else {
        (format!("{key}.txt"), found.text.clone())
    };
    let path = dir.join(name);
    let tmp = path.with_extension("tmp");
    if fs::write(&tmp, body).is_ok() {
        let _ = fs::rename(&tmp, path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_file_links() {
        assert_eq!(
            file_links("[[file:a/b.pdf]] and [[file:c.docx][C]] [[file:d.pdf::3]] [[https:x]]"),
            ["a/b.pdf", "c.docx", "d.pdf"]
        );
    }

    #[test]
    fn cuts_on_a_character_boundary() {
        assert_eq!(cut("ab€".to_string(), 3), "ab");
        assert_eq!(cut("abc".to_string(), 5), "abc");
    }
}
