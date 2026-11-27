//! The sidebar's file list: vault files grouped into folders and sorted by
//! name, or flat and newest first (spec S18), cut to what fits with a
//! "Show more" row.

use std::collections::{BTreeMap, HashSet};

use serde::{Deserialize, Serialize};

/// How the file list is ordered.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Sort {
    /// Folders first, then files, by name ignoring case (the default).
    #[default]
    Name,
    /// Every file, flat, the most recently changed first.
    Changed,
}

impl Sort {
    /// Both orders, for the picker.
    pub const ALL: [Sort; 2] = [Sort::Name, Sort::Changed];
}

impl std::fmt::Display for Sort {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Sort::Name => "By name",
            Sort::Changed => "Last changed",
        })
    }
}

/// One vault file as the sidebar shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileInfo {
    /// Vault-relative path.
    pub path: String,
    /// Number of headings.
    pub headings: usize,
    /// Headings with a not-done keyword.
    pub open_tasks: usize,
    /// Whether a Syncthing conflict copy exists.
    pub conflict: bool,
    /// Last modification time on disk, nanoseconds since the Unix epoch,
    /// so edits from other programs count too (S18 R2).
    pub modified_ns: u64,
}

/// One visible row of the tree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Row {
    /// A folder (`path` has no trailing `/`).
    Folder {
        /// Vault-relative folder path.
        path: String,
        /// Its own name.
        name: String,
        /// Nesting depth, 0 at the root.
        depth: usize,
        /// Whether its contents are shown.
        expanded: bool,
    },
    /// A file.
    File {
        /// Its info.
        info: FileInfo,
        /// File name without `.org`.
        name: String,
        /// Its folder with a trailing `/` (`work/`), shown in grey in the
        /// flat list; empty in the tree, where folders have their own rows.
        folder: String,
        /// Nesting depth.
        depth: usize,
    },
}

#[derive(Default)]
struct Node<'a> {
    folders: BTreeMap<String, Node<'a>>,
    files: Vec<&'a FileInfo>,
}

/// The visible rows in `sort` order. By name: in each folder, sub-folders
/// first, then files, each sorted ignoring case; folders in `collapsed`
/// hide their contents. Last changed: every file, flat, newest first (ties
/// by name).
#[must_use]
pub fn rows(files: &[FileInfo], collapsed: &HashSet<String>, sort: Sort) -> Vec<Row> {
    if sort == Sort::Changed {
        let mut all: Vec<&FileInfo> = files.iter().collect();
        all.sort_by(|a, b| {
            b.modified_ns
                .cmp(&a.modified_ns)
                .then_with(|| a.path.to_lowercase().cmp(&b.path.to_lowercase()))
        });
        return all
            .into_iter()
            .map(|f| {
                let (folder, file) = f
                    .path
                    .rsplit_once('/')
                    .map_or(("", f.path.as_str()), |(d, n)| (d, n));
                Row::File {
                    info: f.clone(),
                    name: file.strip_suffix(".org").unwrap_or(file).to_string(),
                    folder: if folder.is_empty() {
                        String::new()
                    } else {
                        format!("{folder}/")
                    },
                    depth: 0,
                }
            })
            .collect();
    }
    let mut root = Node::default();
    for f in files {
        let mut node = &mut root;
        let mut parts: Vec<&str> = f.path.split('/').collect();
        parts.pop();
        for part in parts {
            node = node.folders.entry(part.to_string()).or_default();
        }
        node.files.push(f);
    }
    let mut out = Vec::new();
    walk(&root, "", 0, collapsed, &mut out);
    out
}

fn walk(
    node: &Node<'_>,
    prefix: &str,
    depth: usize,
    collapsed: &HashSet<String>,
    out: &mut Vec<Row>,
) {
    let mut folders: Vec<(&String, &Node<'_>)> = node.folders.iter().collect();
    folders.sort_by_key(|(name, _)| name.to_lowercase());
    for (name, child) in folders {
        let path = format!("{prefix}{name}");
        let expanded = !collapsed.contains(&path);
        out.push(Row::Folder {
            path: path.clone(),
            name: name.clone(),
            depth,
            expanded,
        });
        if expanded {
            walk(child, &format!("{path}/"), depth + 1, collapsed, out);
        }
    }
    let mut files = node.files.clone();
    files.sort_by_key(|f| f.path.to_lowercase());
    for f in files {
        let file_name = f.path.rsplit('/').next().unwrap_or(&f.path);
        out.push(Row::File {
            info: f.clone(),
            name: file_name
                .strip_suffix(".org")
                .unwrap_or(file_name)
                .to_string(),
            folder: String::new(),
            depth,
        });
    }
}

/// Which of `count` rows to show when only `fit` rows fit, keeping one row
/// for "Show more" (S18 R3): `None` when all fit. The row at `open` (the
/// open file) is always among those shown, in place of the last one.
#[must_use]
pub fn cut(count: usize, fit: usize, open: Option<usize>) -> Option<Vec<usize>> {
    if count <= fit {
        return None;
    }
    let shown = fit.saturating_sub(1).max(1);
    let mut keep: Vec<usize> = (0..shown).collect();
    if let Some(o) = open
        && o >= shown
        && let Some(last) = keep.last_mut()
    {
        *last = o;
    }
    Some(keep)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(path: &str) -> FileInfo {
        FileInfo {
            path: path.into(),
            headings: 0,
            open_tasks: 0,
            conflict: false,
            modified_ns: 0,
        }
    }

    fn names(rows: &[Row]) -> Vec<String> {
        rows.iter()
            .map(|r| match r {
                Row::Folder { name, depth, .. } => format!("{}{name}/", "  ".repeat(*depth)),
                Row::File { name, depth, .. } => format!("{}{name}", "  ".repeat(*depth)),
            })
            .collect()
    }

    #[test]
    fn folders_first_then_files() {
        let files = [
            info("zeta.org"),
            info("Inbox.org"),
            info("projects/b.org"),
            info("projects/old/a.org"),
            info("Archive/x.org"),
        ];
        assert_eq!(
            names(&rows(&files, &HashSet::new(), Sort::Name)),
            [
                "Archive/",
                "  x",
                "projects/",
                "  old/",
                "    a",
                "  b",
                "Inbox",
                "zeta"
            ]
        );
        let collapsed = HashSet::from(["projects".to_string()]);
        assert_eq!(
            names(&rows(&files, &collapsed, Sort::Name)),
            ["Archive/", "  x", "projects/", "Inbox", "zeta"]
        );
    }

    #[test]
    fn last_changed_is_flat_and_newest_first() {
        // S18 R1, R2, R4.
        let at = |path: &str, ns: u64| FileInfo {
            modified_ns: ns,
            ..info(path)
        };
        let files = [at("a.org", 1), at("work/b.org", 3), at("c.org", 3)];
        let r = rows(&files, &HashSet::new(), Sort::Changed);
        let shown: Vec<(String, String)> = r
            .iter()
            .map(|r| match r {
                Row::File { name, folder, .. } => (folder.clone(), name.clone()),
                Row::Folder { .. } => unreachable!(),
            })
            .collect();
        assert_eq!(
            shown,
            [
                (String::new(), "c".to_string()),
                ("work/".to_string(), "b".to_string()),
                (String::new(), "a".to_string())
            ]
        );
    }

    #[test]
    fn cuts_to_what_fits_keeping_the_open_file() {
        // S18 R3.
        assert_eq!(cut(5, 5, None), None);
        assert_eq!(cut(6, 5, None), Some(vec![0, 1, 2, 3]));
        assert_eq!(cut(10, 5, Some(8)), Some(vec![0, 1, 2, 8]));
        assert_eq!(cut(10, 5, Some(1)), Some(vec![0, 1, 2, 3]));
        assert_eq!(cut(10, 1, None), Some(vec![0]), "always one file");
    }
}
