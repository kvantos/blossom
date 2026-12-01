//! The text of imported files, for search (S20 R7). A heading that
//! imported a file (`:SHA256:`) gets the text of its `SOURCE` and of the
//! documents its body links to (an email's attachments), each cached as
//! `<index dir>/text/<sha256>.txt` so it is read from the original once.

use std::fs;
use std::path::Path;

use blossom_core::Document;
use blossom_vault::Vault;

use crate::record::NoteRecord;

/// The cache's folder under the index folder.
pub(crate) const TEXT_DIR: &str = "text";
/// Most text kept per heading, in bytes.
pub(crate) const MAX_TEXT: usize = 256 * 1024;
/// Larger files are skipped, as at import (S20 R16).
const MAX_FILE: u64 = 100 * 1024 * 1024;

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
        if h.property("SHA256").is_none() {
            continue;
        }
        let mut links = h.property("SOURCE").map_or_else(Vec::new, file_links);
        links.extend(file_links(doc.body_text(r.heading)));
        let mut unique: Vec<String> = Vec::new();
        for l in links {
            if !unique.contains(&l) {
                unique.push(l);
            }
        }
        let mut text = String::new();
        for link in unique {
            let Some(t) = file_text(vault, cache, path, &link) else {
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

/// The text of the file `link` (written in `org_file`) points to: from
/// the cache, else read from the file and cached. `None` for a file outside
/// the vault, a missing or too large one, or one with no text to read.
fn file_text(vault: &Vault, cache: Option<&Path>, org_file: &str, link: &str) -> Option<String> {
    let full = vault.resolve_link(org_file, link);
    // Only the vault's own files: a note can't pull others into the index.
    vault.relative_path(&full)?;
    if fs::metadata(&full).ok()?.len() > MAX_FILE {
        return None;
    }
    let bytes = fs::read(&full).ok()?;
    let sha = blossom_vault::sha256(&bytes);
    let cached = cache.map(|dir| dir.join(TEXT_DIR).join(format!("{sha}.txt")));
    if let Some(c) = &cached
        && let Ok(text) = fs::read_to_string(c)
    {
        return Some(text);
    }
    let name = full.file_name()?.to_string_lossy().into_owned();
    let text = blossom_vault::file_text(&name, &sha, &bytes)?;
    // No text (a scan) isn't kept: reading the scan (S20 R13) fills it.
    if !text.trim().is_empty()
        && let Some(c) = &cached
        && let Some(dir) = c.parent()
        && fs::create_dir_all(dir).is_ok()
    {
        // Written whole, then renamed, so a half-written file is never read.
        let tmp = c.with_extension("tmp");
        if fs::write(&tmp, &text).is_ok() {
            let _ = fs::rename(&tmp, c);
        }
    }
    Some(text)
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
