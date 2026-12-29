//! What the app remembers between runs that isn't a setting: the file last
//! open in each notes folder, and how the agenda was last shown. Kept in `state.toml` in the platform data
//! folder; losing it only means starting on the inbox again.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::tree::FileInfo;

/// The remembered state.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default)]
pub struct State {
    /// Notes folder (as an absolute path) → the vault-relative file last open.
    pub last_file: BTreeMap<String, String>,
    /// The agenda's last scope: week, month, quarter or year.
    pub agenda_scope: crate::agenda::Scope,
    /// The agenda's timeline was closed.
    pub timeline_closed: bool,
    /// The agenda's three-month strip was closed.
    pub months_closed: bool,
    /// The height of the week's ongoing bars, when their border was dragged
    /// (S29 R3).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agenda_bars: Option<u16>,
    /// Notes folder → the files the agenda shows, when not all of them.
    pub agenda_files: BTreeMap<String, Vec<String>>,
    /// Notes folder → the sidebar's order, when not by name (S18 R1).
    pub file_sort: BTreeMap<String, crate::tree::Sort>,
    /// Earlier searches, newest first (S24 R7).
    pub searches: Vec<String>,
    /// File (full path) → its heading list's order, when not file order
    /// (S21 R1).
    pub heading_sort: BTreeMap<String, crate::headings::Sort>,
    /// File (full path) → how much larger than the default its text is, in
    /// pixels (S30 R1, R2).
    pub text_size: BTreeMap<String, i32>,
    /// The language of the last code block made with the toolbar (S23 R2).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code_language: Option<String>,
    /// The `AppImage`'s applications-menu entry: on, taken away in
    /// Settings, or not added yet (S24 R3).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub desktop_entry: Option<bool>,
}

/// How many searches are remembered.
pub const SEARCHES: usize = 50;

/// `state.toml` in the platform data folder.
#[must_use]
pub fn default_path() -> Option<PathBuf> {
    blossom_vault::config::data_dir().map(|d| d.join("state.toml"))
}

impl State {
    /// Remembers `query` as the newest search: once (in any letter case),
    /// at most [`SEARCHES`] (S24 R7). Whether anything changed.
    pub fn remember_search(&mut self, query: &str) -> bool {
        let query = query.trim();
        if query.is_empty() || self.searches.first().is_some_and(|q| q == query) {
            return false;
        }
        self.searches.retain(|q| !q.eq_ignore_ascii_case(query));
        self.searches.insert(0, query.to_string());
        self.searches.truncate(SEARCHES);
        true
    }

    /// The state at `path`; empty when missing or unreadable (it is only a
    /// convenience, so a broken file is not worth a message).
    #[must_use]
    pub fn load(path: &Path) -> State {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|t| toml::from_str(&t).ok())
            .unwrap_or_default()
    }

    /// Writes the state to `path` (a temporary file, then a rename).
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

    /// The key for a notes folder.
    fn key(root: &Path) -> String {
        root.canonicalize()
            .unwrap_or_else(|_| root.to_path_buf())
            .display()
            .to_string()
    }

    /// The file last open in `root`, if remembered.
    #[must_use]
    pub fn last_file(&self, root: &Path) -> Option<&str> {
        self.last_file.get(&State::key(root)).map(String::as_str)
    }

    /// The files the agenda shows in `root`; `None` for all of them.
    #[must_use]
    pub fn agenda_files(&self, root: &Path) -> Option<&[String]> {
        self.agenda_files.get(&State::key(root)).map(Vec::as_slice)
    }

    /// Shows only `files` in `root`'s agenda (`None`: all of them).
    pub fn set_agenda_files(&mut self, root: &Path, files: Option<Vec<String>>) {
        let key = State::key(root);
        match files {
            Some(f) => {
                self.agenda_files.insert(key, f);
            }
            None => {
                self.agenda_files.remove(&key);
            }
        }
    }

    /// The sidebar's order in `root`.
    #[must_use]
    pub fn file_sort(&self, root: &Path) -> crate::tree::Sort {
        self.file_sort
            .get(&State::key(root))
            .copied()
            .unwrap_or_default()
    }

    /// Orders `root`'s sidebar by `sort` (by name is the default, so it is
    /// not stored).
    pub fn set_file_sort(&mut self, root: &Path, sort: crate::tree::Sort) {
        let key = State::key(root);
        if sort == crate::tree::Sort::default() {
            self.file_sort.remove(&key);
        } else {
            self.file_sort.insert(key, sort);
        }
    }

    /// How much larger than the default `file`'s text is (S30 R1).
    pub fn text_size(&self, file: &Path) -> i32 {
        self.text_size
            .get(&file.to_string_lossy().into_owned())
            .copied()
            .unwrap_or_default()
    }

    /// Remembers `file`'s text size, `larger` than the default (0 forgets
    /// it).
    pub fn set_text_size(&mut self, file: &Path, larger: i32) {
        let key = file.to_string_lossy().into_owned();
        if larger == 0 {
            self.text_size.remove(&key);
        } else {
            self.text_size.insert(key, larger);
        }
    }

    /// The heading list's order for `file` (a full path).
    pub fn heading_sort(&self, file: &Path) -> crate::headings::Sort {
        self.heading_sort
            .get(&file.to_string_lossy().into_owned())
            .copied()
            .unwrap_or_default()
    }

    /// Remembers the heading list's order for `file` (S21 R1).
    pub fn set_heading_sort(&mut self, file: &Path, sort: crate::headings::Sort) {
        let key = file.to_string_lossy().into_owned();
        if sort == crate::headings::Sort::default() {
            self.heading_sort.remove(&key);
        } else {
            self.heading_sort.insert(key, sort);
        }
    }

    /// Remembers `file` as open in `root`; whether that changed anything.
    pub fn set_last_file(&mut self, root: &Path, file: &str) -> bool {
        let key = State::key(root);
        if self.last_file.get(&key).is_some_and(|f| f == file) {
            return false;
        }
        self.last_file.insert(key, file.to_string());
        true
    }
}

/// The file to open when a notes folder opens: the last one open there if
/// it still exists, else the inbox if it exists, else none.
#[must_use]
pub fn start_file(last: Option<&str>, inbox: &str, files: &[FileInfo]) -> Option<String> {
    let exists = |p: &str| files.iter().any(|f| f.path == p);
    last.filter(|p| exists(p))
        .or_else(|| Some(inbox).filter(|p| exists(p)))
        .map(String::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn searches_are_remembered_newest_first_once() {
        // S24 R7.
        let mut s = State::default();
        assert!(!s.remember_search("  "));
        assert!(s.remember_search("garden"));
        assert!(s.remember_search("t.work"));
        assert!(!s.remember_search("t.work"));
        assert!(s.remember_search(" Garden "));
        assert_eq!(s.searches, ["Garden", "t.work"]);
        for n in 0..60 {
            s.remember_search(&format!("q{n}"));
        }
        assert_eq!(s.searches.len(), SEARCHES);
        assert_eq!(s.searches[0], "q59");
    }

    fn info(path: &str) -> FileInfo {
        FileInfo {
            path: path.into(),
            headings: 0,
            open_tasks: 0,
            conflict: false,
            modified_ns: 0,
        }
    }

    #[test]
    fn start_file_prefers_the_last_then_the_inbox() {
        let files = [info("inbox.org"), info("work/plan.org")];
        let pick = |last, inbox| start_file(last, inbox, &files);
        assert_eq!(
            pick(Some("work/plan.org"), "inbox.org").as_deref(),
            Some("work/plan.org")
        );
        assert_eq!(
            pick(Some("gone.org"), "inbox.org").as_deref(),
            Some("inbox.org")
        );
        assert_eq!(pick(None, "inbox.org").as_deref(), Some("inbox.org"));
        assert_eq!(pick(None, "in.org"), None);
    }

    #[test]
    fn save_then_load() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sub/state.toml");
        assert_eq!(State::load(&path), State::default());
        let mut s = State::default();
        assert!(s.set_last_file(dir.path(), "a.org"));
        assert!(!s.set_last_file(dir.path(), "a.org"));
        s.save(&path).unwrap();
        let back = State::load(&path);
        assert_eq!(back.last_file(dir.path()), Some("a.org"));
        std::fs::write(&path, "not toml [").unwrap();
        assert_eq!(State::load(&path), State::default());
    }
}
