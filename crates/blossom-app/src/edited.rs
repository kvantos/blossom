//! When each heading's own text last changed (S28 R5–R7), for the
//! "Recently edited" order. Kept as `edited.toml` in Blossom's own data,
//! never in the notes; losing it only loses the order.
//!
//! Per file it holds a hash of every heading's own text (title, metadata
//! and body, without the stars and without its children) and when that
//! text was first seen. A heading that moves keeps its hash, so it keeps
//! its time.

use std::collections::BTreeMap;
use std::path::Path;

use blossom_core::{Document, Timestamp};
use serde::{Deserialize, Serialize};

/// Hash (hex) → seconds since 1970; 0 for text there from the start.
type Times = BTreeMap<String, i64>;

/// The times of every file seen, by full path.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(transparent)]
pub struct Edited(BTreeMap<String, Times>);

/// FNV-1a: the same on every computer and in every version, which the
/// standard library's hasher doesn't promise.
fn hash(text: &str) -> String {
    let h = text.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    });
    format!("{h:016x}")
}

/// Heading `i`'s own text, hashed.
fn own(doc: &Document, i: usize) -> Option<String> {
    let spans = &doc.heading(i)?.spans;
    Some(hash(
        doc.text()
            .get(spans.stars.end..spans.section_end)?
            .trim_end(),
    ))
}

/// The latest date written inside heading `i`: `CLOSED`, a logbook note,
/// `CREATED`.
fn written(doc: &Document, i: usize) -> Option<i64> {
    let h = doc.heading(i)?;
    let created = h
        .properties
        .iter()
        .filter(|(k, _)| k.eq_ignore_ascii_case("CREATED"))
        .map(|(_, v)| v.as_str());
    let scanned = h
        .logbook
        .iter()
        .map(String::as_str)
        .chain(created)
        .flat_map(|text| Timestamp::scan(text).into_iter().map(|(_, t)| t));
    scanned
        .chain(h.planning.closed.clone())
        .map(|t| {
            t.date
                .and_time(t.time.unwrap_or_default())
                .and_utc()
                .timestamp()
        })
        .max()
}

impl Edited {
    /// The times at `path`; none when missing or unreadable.
    #[must_use]
    pub fn load(path: &Path) -> Edited {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|t| toml::from_str(&t).ok())
            .unwrap_or_default()
    }

    /// Writes them to `path` (a temporary file, then a rename).
    ///
    /// # Errors
    /// When the folder or file can't be written.
    pub fn save(&self, path: &Path) -> Result<(), String> {
        let fail = |e: &dyn std::fmt::Display| format!("{}: {e}", path.display());
        let text = toml::to_string(self).map_err(|e| fail(&e))?;
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| fail(&e))?;
        }
        let tmp = path.with_extension("toml.tmp");
        std::fs::write(&tmp, text).map_err(|e| fail(&e))?;
        std::fs::rename(&tmp, path).map_err(|e| fail(&e))
    }

    /// `file` now reads `doc`, changed at `when`. Text not seen before gets
    /// that time; in a file never seen before nothing counts as edited.
    /// Whether anything changed.
    pub fn see(&mut self, file: &str, doc: &Document, when: i64) -> bool {
        let old = self.0.get(file);
        let new: Times = (0..doc.headings().len())
            .filter_map(|i| own(doc, i))
            .map(|h| {
                let time = old.map_or(0, |o| o.get(&h).copied().unwrap_or(when));
                (h, time)
            })
            .collect();
        if old == Some(&new) {
            return false;
        }
        self.0.insert(file.to_string(), new);
        true
    }

    /// Keeps the times of a file that gets a new name.
    pub fn renamed(&mut self, from: &str, to: &str) {
        if let Some(times) = self.0.get(from).cloned() {
            self.0.insert(to.to_string(), times);
        }
    }

    /// The headings of `doc` by when they changed, for sorting: text not
    /// seen yet (being typed) is the latest.
    #[must_use]
    pub fn times(&self, file: &str, doc: &Document) -> Vec<Option<i64>> {
        let known = self.0.get(file);
        (0..doc.headings().len())
            .map(|i| {
                let seen = known.map(|k| own(doc, i).and_then(|h| k.get(&h).copied()));
                match seen {
                    Some(None) => Some(i64::MAX),
                    Some(Some(t)) if t > 0 => Some(t),
                    _ => written(doc, i),
                }
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use blossom_core::Keywords;

    fn doc(text: &str) -> Document {
        Document::parse(text, Keywords::default())
    }

    #[test]
    fn only_a_headings_own_text_counts() {
        // S28 R5, R6.
        let mut e = Edited::default();
        let first = doc("* a\n** b\ntext\n* c\n* d\nCLOSED: [2026-12-01 Tue 10:00]\n");
        assert!(e.see("/n.org", &first, 100));
        assert!(!e.see("/n.org", &first, 200), "nothing new");
        let closed = written(&first, 3);
        assert!(closed.is_some());
        // Never changed: only the date written inside.
        assert_eq!(e.times("/n.org", &first), [None, None, None, closed]);
        // b changes: b alone, not a, its parent.
        let second = doc("* a\n** b\nnew text\n* c\n* d\nCLOSED: [2026-12-01 Tue 10:00]\n");
        assert_eq!(e.times("/n.org", &second)[1], Some(i64::MAX), "being typed");
        assert!(e.see("/n.org", &second, 300));
        assert_eq!(e.times("/n.org", &second), [None, Some(300), None, closed]);
        // b moves under c, one level the same, then to the top: no edit.
        let moved = doc("* b\nnew text\n* a\n* c\n* d\nCLOSED: [2026-12-01 Tue 10:00]\n");
        assert!(!e.see("/n.org", &moved, 400));
        assert_eq!(e.times("/n.org", &moved)[0], Some(300));
        e.renamed("/n.org", "/m.org");
        assert_eq!(e.times("/m.org", &moved)[0], Some(300));
    }

    #[test]
    fn dates_written_inside_stand_in() {
        let d = doc(
            "* TODO x\n:PROPERTIES:\n:CREATED: [2026-11-01 Sun 09:00]\n:END:\n:LOGBOOK:\n\
             - Note taken on [2026-11-20 Fri 12:00]\n:END:\n* y\n",
        );
        let at = |s: &str| {
            chrono::NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M")
                .unwrap()
                .and_utc()
                .timestamp()
        };
        let times = Edited::default().times("/n.org", &d);
        assert_eq!(times, [Some(at("2026-11-20 12:00")), None]);
    }

    #[test]
    fn times_survive_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("data/edited.toml");
        assert_eq!(Edited::load(&path), Edited::default());
        let mut e = Edited::default();
        e.see("/n \"1\".org", &doc("* a\n"), 5);
        e.see("/n \"1\".org", &doc("* a\n* b\n"), 6);
        e.save(&path).unwrap();
        assert_eq!(Edited::load(&path), e);
    }
}
