//! `~/.config/blossom/config.toml`, shared by `blsm` and the app.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use blossom_core::capture::{Target, TreeType};
use serde::Deserialize;

pub mod edit;

/// The settings file. Every field is optional.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    /// The vault folder (`~` is expanded).
    pub vault: Option<String>,
    /// TODO keywords, `"TODO NEXT | DONE CANCELLED"`.
    pub keywords: Option<String>,
    /// Org's default priority for `p.X` and `o.p`.
    pub default_priority: Option<String>,
    /// Where `blsm capture` writes, vault-relative. Default `inbox.org`.
    pub inbox: Option<String>,
    /// Extra ignore globs, as in `.blsmignore`.
    pub ignore: Vec<String>,
    /// Days before a DEADLINE that the agenda lists it as due soon, when it
    /// has no `-Nd` of its own (Emacs's `org-deadline-warning-days`). Default 14.
    pub deadline_warning_days: Option<u32>,
    /// Where headings are archived when the file doesn't say (Emacs's
    /// `org-archive-location`). Default `%s_archive::`.
    pub archive: Option<String>,
    /// Capture templates; none means the built-in ones.
    pub capture: Vec<CaptureConfig>,
    /// The attachments folder name, beside each org file. Default `attachments`.
    pub attachments: Option<String>,
    /// Semantic search (`[semantic]`).
    pub semantic: SemanticConfig,
    /// The app's colours and fonts (`[appearance]`).
    pub appearance: AppearanceConfig,
    /// The app's note editor (`[editor]`).
    pub editor: EditorConfig,
    /// The app's agenda (`[agenda]`).
    pub agenda: AgendaConfig,
    /// `[headings]`: the heading list (S21).
    pub headings: HeadingsConfig,
    /// `[import]`: summaries and OCR for imported files (S20).
    pub import: ImportConfig,
    /// `[writing]`: spelling, grammar and style (S33).
    pub writing: WritingConfig,
}

/// The `[writing]` table: where `OfflineGloss` is. Without any of it, the
/// `offlinegloss` program on PATH is used.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct WritingConfig {
    /// The program.
    pub program: Option<String>,
    /// A server's address, used instead of the program.
    pub server: Option<String>,
    /// The server's access token.
    pub token: Option<Secret>,
}

/// Text that is never shown in messages or logs.
#[derive(Clone, Default, Deserialize, PartialEq, Eq)]
#[serde(transparent)]
pub struct Secret(pub String);

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Secret(…)")
    }
}

/// What a parser says is wrong with a config's `text`: `full`, which
/// quotes the line at `span`, or only `message` when a secret may be in
/// that line (S33 R9).
#[must_use]
pub fn problem(
    message: &str,
    full: String,
    span: Option<std::ops::Range<usize>>,
    text: &str,
) -> String {
    let line = span.and_then(|at| {
        let start = text.get(..at.start)?.rfind('\n').map_or(0, |n| n + 1);
        let end = text.get(at.end..)?.find('\n');
        text.get(start..end.map_or(text.len(), |n| at.end + n))
    });
    if line.is_none_or(|l| l.contains("token")) {
        message.to_string()
    } else {
        full
    }
}

fn parse(text: &str) -> Result<Config, String> {
    toml::from_str(text).map_err(|e| problem(e.message(), e.to_string(), e.span(), text))
}

/// The `[agenda]` table, read by the app. The app checks the values and
/// falls back to its defaults.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct AgendaConfig {
    /// `system` (default), `monday`, `sunday` or `saturday`.
    pub week_start: Option<String>,
    /// Whole hours, `"08:00-20:00"` (default).
    pub working_hours: Option<String>,
    /// Up to two extra time zones, IANA names such as `"Asia/Tokyo"`.
    pub time_zones: Vec<String>,
}

/// The `[headings]` table: how the heading list sorts and labels (S21).
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct HeadingsConfig {
    /// The keywords that mean "in progress" (default `["IN-PROGRESS"]`).
    pub in_progress: Option<Vec<String>>,
}

impl HeadingsConfig {
    /// The "in progress" keywords, or the default.
    #[must_use]
    pub fn in_progress(&self) -> Vec<String> {
        self.in_progress
            .clone()
            .unwrap_or_else(|| vec!["IN-PROGRESS".to_string()])
    }
}

/// The `[editor]` table, read by the app.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct EditorConfig {
    /// Emacs keys in the editor (C-f, C-k, M-f, …); default on.
    pub emacs_keys: Option<bool>,
}

/// The `[appearance]` table, read by the app. Every field is optional; the
/// app checks the values and falls back to its defaults.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct AppearanceConfig {
    /// `blossom` (default), `solarized` or `gray`.
    pub colours: Option<String>,
    /// `system` (default), `light` or `dark`.
    pub mode: Option<String>,
    /// The note text's font family; none or empty for the default.
    pub read_font: Option<String>,
    /// The note text's size in pixels.
    pub read_size: Option<u32>,
    /// The editor's font family; none or empty for the default.
    pub editor_font: Option<String>,
    /// The editor's size in pixels.
    pub editor_size: Option<u32>,
    /// Chinese, Japanese and Korean characters in percent of the letters
    /// beside them, 100 to 200.
    pub cjk_size: Option<u32>,
    /// The top bar's labels: `none` (default; a hint on hover), `below` or
    /// `beside` the icons.
    pub top_bar_labels: Option<String>,
}

/// `[import]`: how imported files get their summaries (S20 R15) and are
/// read when scanned (R13). None of it is needed: the defaults are the
/// `SmolLM3` summary model and OCR by whatever is installed.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct ImportConfig {
    /// `smollm3` (default), `gemma4`, `lfm2`, `server` or `off`; also
    /// writes answers (S35).
    pub summary: Option<String>,
    /// Whether the built-in models use a graphics card: `auto` (default),
    /// `on` or `off` (S36 R3).
    pub graphics: Option<String>,
    /// The key of the capture template imports use (S20 R10); default:
    /// the built-in Import entry, at the bottom of the inbox.
    pub template: Option<String>,
    /// For `server`: an OpenAI-compatible API base, default
    /// `http://localhost:11434/v1` (Ollama).
    pub server: Option<String>,
    /// For `server`: the chat model name, default `gemma3:4b`.
    pub server_model: Option<String>,
    /// For `server`: the environment variable holding an API key.
    pub api_key_env: Option<String>,
    /// `auto` (default), `builtin`, `tesseract` or `off`.
    pub ocr: Option<String>,
    /// Tesseract's languages, e.g. `["eng", "rus"]`; default: all
    /// installed.
    pub languages: Option<Vec<String>>,
}

/// The `[semantic]` table. Every field is optional; with none, search by
/// meaning uses the built-in English model.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct SemanticConfig {
    /// `english` (default), `english-base`, `english-mini`,
    /// `multilingual`, `multilingual-base`, `custom` or `server`.
    pub model: Option<String>,
    /// For `custom`: the folder holding the model's `config.json`,
    /// `tokenizer.json` and `model.safetensors`.
    pub custom_path: Option<String>,
    /// For `custom`: put before each search, as the model card says
    /// (e.g. `query: `).
    pub query_prefix: Option<String>,
    /// For `custom`: put before each note's text (e.g. `passage: `).
    pub passage_prefix: Option<String>,
    /// For `server`: an OpenAI-compatible API base, default
    /// `http://localhost:11434/v1` (Ollama).
    pub server: Option<String>,
    /// For `server`: the embedding model name, default `nomic-embed-text`.
    pub server_model: Option<String>,
    /// For `server`: the environment variable holding an API key, if the
    /// server needs one (e.g. `OPENAI_API_KEY`).
    pub api_key_env: Option<String>,
}

/// One `[[capture]]` table.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct CaptureConfig {
    /// A short key, e.g. `t`, for `blsm capture -t t`.
    pub key: String,
    /// The name shown in the app.
    pub name: String,
    /// Vault-relative target file; default: `inbox`.
    pub file: Option<String>,
    /// `bottom` (default), `top`, `heading` or `datetree`.
    pub target: Option<String>,
    /// For `heading` and `datetree`: an outline path, `Projects/Blossom`.
    pub heading: Option<String>,
    /// For `heading` and `datetree`: an `:ID:` or `:CUSTOM_ID:` (tried before `heading`).
    pub id: Option<String>,
    /// For `heading`: insert as the first child instead of the last.
    pub first: bool,
    /// For `datetree`: `day` (default), `week` or `month`.
    pub tree: Option<String>,
    /// The template text, e.g. `* TODO %?`.
    pub template: String,
}

/// A capture template ready to use.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Template {
    /// Short key.
    pub key: String,
    /// Display name.
    pub name: String,
    /// Vault-relative target file.
    pub file: String,
    /// Where in the file.
    pub target: Target,
    /// The template text.
    pub template: String,
    /// The app files the entry in the open file instead of `file`: true for
    /// the built-in Note and TODO, and for a configured template with no
    /// `file` whose target is the top or bottom (a heading or date tree
    /// names a place in its own file). `blsm` has no open file and ignores it.
    pub follows_open_file: bool,
}

impl Config {
    /// The capture template imports use (S20 R10): `None` for the
    /// built-in one.
    ///
    /// # Errors
    ///
    /// When `[import] template` names no capture template.
    pub fn import_template(&self) -> Result<Option<Template>, String> {
        let Some(key) = self.import.template.as_deref().map(str::trim) else {
            return Ok(None);
        };
        let templates = self.templates()?;
        templates
            .into_iter()
            .find(|t| t.key == key)
            .map(Some)
            .ok_or_else(|| format!("[import] template: no capture template has the key {key:?}"))
    }

    /// The configured TODO keywords, or the default.
    #[must_use]
    pub fn keywords(&self) -> blossom_core::Keywords {
        self.keywords.as_deref().map_or_else(
            blossom_core::Keywords::default,
            blossom_core::Keywords::parse,
        )
    }
}

impl Config {
    /// The inbox file: `inbox`, else `inbox.org`.
    #[must_use]
    pub fn inbox(&self) -> String {
        self.inbox
            .clone()
            .unwrap_or_else(|| "inbox.org".to_string())
    }

    /// The attachments folder name.
    #[must_use]
    pub fn attachments_folder(&self) -> &str {
        self.attachments
            .as_deref()
            .filter(|f| !f.trim().is_empty())
            .unwrap_or(crate::attach::DEFAULT_FOLDER)
    }

    /// The deadline warning window in days.
    #[must_use]
    pub fn warning_days(&self) -> i64 {
        i64::from(self.deadline_warning_days.unwrap_or(14))
    }

    /// The default archive location.
    #[must_use]
    pub fn archive_location(&self) -> &str {
        self.archive
            .as_deref()
            .unwrap_or(blossom_core::archive::DEFAULT_LOCATION)
    }

    /// The capture templates, or the built-in ones (a note and a TODO at the
    /// bottom of the inbox, a journal entry in a date tree of `journal.org`)
    /// when none are configured.
    ///
    /// # Errors
    ///
    /// A message naming the template with a bad `target` or `tree`, a
    /// missing key or a repeated one.
    pub fn templates(&self) -> Result<Vec<Template>, String> {
        if self.capture.is_empty() {
            let t = |key: &str, name: &str, file: String, target, template: &str| Template {
                key: key.into(),
                name: name.into(),
                file,
                follows_open_file: target == Target::Bottom,
                target,
                template: template.into(),
            };
            return Ok(vec![
                t("n", "Note", self.inbox(), Target::Bottom, "* %?"),
                t("t", "TODO", self.inbox(), Target::Bottom, "* TODO %?"),
                t(
                    "j",
                    "Journal",
                    "journal.org".into(),
                    Target::Datetree {
                        id: None,
                        path: Vec::new(),
                        tree: TreeType::Day,
                    },
                    "* %U %?",
                ),
            ]);
        }
        let mut out: Vec<Template> = Vec::new();
        for c in &self.capture {
            let who = if c.name.is_empty() { &c.key } else { &c.name };
            if c.key.trim().is_empty() {
                return Err(format!("capture template {who:?} has no key"));
            }
            if out.iter().any(|o| o.key == c.key) {
                return Err(format!("two capture templates have the key {:?}", c.key));
            }
            let path: Vec<String> = c
                .heading
                .as_deref()
                .unwrap_or("")
                .split('/')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(String::from)
                .collect();
            let id = c.id.clone().filter(|i| !i.trim().is_empty());
            let target = match c.target.as_deref().unwrap_or("bottom") {
                "bottom" => Target::Bottom,
                "top" => Target::Top,
                "heading" if id.is_none() && path.is_empty() => {
                    return Err(format!(
                        "capture template {who:?}: target \"heading\" needs `heading` or `id`"
                    ));
                }
                "heading" => Target::Heading {
                    id,
                    path,
                    first: c.first,
                },
                "datetree" => Target::Datetree {
                    id,
                    path,
                    tree: match c.tree.as_deref().unwrap_or("day") {
                        "day" => TreeType::Day,
                        "week" => TreeType::Week,
                        "month" => TreeType::Month,
                        other => {
                            return Err(format!(
                                "capture template {who:?}: unknown tree {other:?} (day, week or month)"
                            ));
                        }
                    },
                },
                other => {
                    return Err(format!(
                        "capture template {who:?}: unknown target {other:?} (bottom, top, heading or datetree)"
                    ));
                }
            };
            out.push(Template {
                key: c.key.clone(),
                name: if c.name.is_empty() {
                    c.key.clone()
                } else {
                    c.name.clone()
                },
                file: c.file.clone().unwrap_or_else(|| self.inbox()),
                follows_open_file: c.file.is_none()
                    && matches!(target, Target::Top | Target::Bottom),
                target,
                template: c.template.clone(),
            });
        }
        Ok(out)
    }
}

impl Config {
    /// Reads `path`; a missing file is an empty config.
    ///
    /// # Errors
    ///
    /// A message naming the file when it can't be read or parsed.
    pub fn load(path: &Path) -> Result<Config, String> {
        match fs::read_to_string(path) {
            Ok(text) => parse(&text).map_err(|e| format!("{}: {e}", path.display())),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Config::default()),
            Err(e) => Err(format!("{}: {e}", path.display())),
        }
    }
}

/// `$XDG_CONFIG_HOME/blossom/config.toml`, else `~/.config/blossom/config.toml`
/// (on macOS too, as is usual for command-line tools).
#[must_use]
pub fn default_path() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| home().map(|h| h.join(".config")))?;
    Some(base.join("blossom").join("config.toml"))
}

fn home() -> Option<PathBuf> {
    directories::BaseDirs::new().map(|b| b.home_dir().to_path_buf())
}

/// Expands a leading `~/`.
#[must_use]
pub fn expand(path: &str) -> PathBuf {
    match (path.strip_prefix("~/"), home()) {
        (Some(rest), Some(h)) => h.join(rest),
        _ if path == "~" => home().unwrap_or_else(|| PathBuf::from(path)),
        _ => PathBuf::from(path),
    }
}

/// `path` as written in the config: `~/…` when it is in the home folder,
/// so the file still works after the home folder moves.
#[must_use]
pub fn contract(path: &Path) -> String {
    contract_in(path, home().as_deref())
}

fn contract_in(path: &Path, home: Option<&Path>) -> String {
    match home.and_then(|h| path.strip_prefix(h).ok()) {
        Some(rest) if rest.as_os_str().is_empty() => "~".to_string(),
        Some(rest) if rest.to_str().is_some() => format!("~/{}", rest.display()),
        _ => path.display().to_string(),
    }
}

/// The index folder for a vault: under the platform cache folder, one per
/// vault, named after the folder plus a stable hash of its full path.
#[must_use]
pub fn index_dir(vault: &Path) -> Option<PathBuf> {
    let cache = cache_dir()?;
    let full = vault.canonicalize().unwrap_or_else(|_| vault.to_path_buf());
    let name: String = full
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("vault")
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let hash = fnv1a(full.to_string_lossy().as_bytes());
    Some(cache.join("index").join(format!("{name}-{hash:016x}")))
}

/// The data folder, for downloaded models and the app's state:
/// `$XDG_DATA_HOME/blossom`, else `~/.local/share/blossom`, on Linux and
/// macOS alike (S24 R4; macOS used `~/Library/Application Support`).
#[must_use]
pub fn data_dir() -> Option<PathBuf> {
    data_home().map(|d| d.join("blossom"))
}

/// `$XDG_DATA_HOME`, else `~/.local/share`: where desktop entries and
/// icons go on Linux.
#[must_use]
pub fn data_home() -> Option<PathBuf> {
    xdg("XDG_DATA_HOME", ".local/share")
}

/// The cache folder, for indexes and vectors: `$XDG_CACHE_HOME/blossom`,
/// else `~/.cache/blossom`, on Linux and macOS alike (S24 R4).
#[must_use]
pub fn cache_dir() -> Option<PathBuf> {
    xdg("XDG_CACHE_HOME", ".cache").map(|d| d.join("blossom"))
}

/// `$var` when it is an absolute path, else `~/fallback`.
fn xdg(var: &str, fallback: &str) -> Option<PathBuf> {
    std::env::var_os(var)
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| home().map(|h| h.join(fallback)))
}

/// Moves the data and cache folders older versions used on macOS
/// (`~/Library/Application Support/blossom`, `~/Library/Caches/blossom`)
/// to [`data_dir`] and [`cache_dir`], once. What was moved, for the user;
/// nothing on Linux, where the folders were already these.
#[must_use]
pub fn move_old_folders() -> Vec<String> {
    let Some(old) = directories::ProjectDirs::from("", "", "blossom") else {
        return Vec::new();
    };
    let pairs = [
        (old.data_dir().to_path_buf(), data_dir()),
        (old.cache_dir().to_path_buf(), cache_dir()),
    ];
    let mut said = Vec::new();
    for (from, to) in pairs {
        let Some(to) = to else { continue };
        if from == to {
            continue;
        }
        match move_folder(&from, &to) {
            Ok(false) => {}
            Ok(true) => said.push(format!(
                "Moved {} to {}, the same folder as on Linux",
                contract(&from),
                contract(&to)
            )),
            Err(e) => said.push(format!(
                "Couldn't move {} to {}: {e}",
                contract(&from),
                contract(&to)
            )),
        }
    }
    said
}

/// Moves what's in `from` into `to`, keeping anything already in `to`,
/// then removes `from` if it ended up empty. Whether anything moved.
///
/// # Errors
/// When a file can't be moved or copied.
pub fn move_folder(from: &Path, to: &Path) -> std::io::Result<bool> {
    if !from.is_dir() {
        return Ok(false);
    }
    std::fs::create_dir_all(to)?;
    let mut moved = false;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if target.exists() {
            continue;
        }
        // A rename on one disk; a copy (then removal) across disks.
        if std::fs::rename(entry.path(), &target).is_err() {
            copy_all(&entry.path(), &target)?;
            remove_all(&entry.path())?;
        }
        moved = true;
    }
    // Left alone when something stayed (it was already in `to`).
    let _ = std::fs::remove_dir(from);
    Ok(moved)
}

fn copy_all(from: &Path, to: &Path) -> std::io::Result<()> {
    if from.is_dir() {
        std::fs::create_dir_all(to)?;
        for entry in std::fs::read_dir(from)? {
            let entry = entry?;
            copy_all(&entry.path(), &to.join(entry.file_name()))?;
        }
        Ok(())
    } else {
        std::fs::copy(from, to).map(|_| ())
    }
}

fn remove_all(path: &Path) -> std::io::Result<()> {
    if path.is_dir() {
        std::fs::remove_dir_all(path)
    } else {
        std::fs::remove_file(path)
    }
}

/// FNV-1a: stable across Rust versions, unlike `DefaultHasher`.
fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_folders_move_without_replacing_anything() {
        // S24 R4: the macOS folders move to the Linux ones once.
        let dir = tempfile::tempdir().unwrap();
        let (old, new) = (dir.path().join("old"), dir.path().join("new"));
        assert!(!move_folder(&old, &new).unwrap());
        std::fs::create_dir_all(old.join("models/bge")).unwrap();
        std::fs::write(old.join("models/bge/model.safetensors"), "weights").unwrap();
        std::fs::write(old.join("state.toml"), "old").unwrap();
        std::fs::create_dir_all(&new).unwrap();
        std::fs::write(new.join("state.toml"), "new").unwrap();
        assert!(move_folder(&old, &new).unwrap());
        assert_eq!(
            std::fs::read_to_string(new.join("models/bge/model.safetensors")).unwrap(),
            "weights"
        );
        // What was already there stays; the old copy stays with it.
        assert_eq!(
            std::fs::read_to_string(new.join("state.toml")).unwrap(),
            "new"
        );
        assert!(old.join("state.toml").exists() && !old.join("models").exists());
        // Copying works too (as across disks).
        let (a, b) = (dir.path().join("a"), dir.path().join("b"));
        std::fs::create_dir_all(a.join("x")).unwrap();
        std::fs::write(a.join("x/f"), "1").unwrap();
        copy_all(&a, &b).unwrap();
        remove_all(&a).unwrap();
        assert_eq!(std::fs::read_to_string(b.join("x/f")).unwrap(), "1");
        assert!(!a.exists());
    }

    #[test]
    fn parses_semantic_table() {
        let c: Config = toml::from_str(
            "[semantic]\nmodel = \"server\"\nserver = \"http://h/v1\"\nserver_model = \"m\"\napi_key_env = \"KEY\"\n",
        )
        .unwrap();
        assert_eq!(
            c.semantic,
            SemanticConfig {
                model: Some("server".into()),
                server: Some("http://h/v1".into()),
                server_model: Some("m".into()),
                api_key_env: Some("KEY".into()),
                ..SemanticConfig::default()
            }
        );
        assert_eq!(Config::default().semantic, SemanticConfig::default());
        assert!(toml::from_str::<Config>("[semantic]\nmodle = \"x\"\n").is_err());
    }

    #[test]
    fn a_token_is_never_shown() {
        // S33 R9.
        let text = "[writing]\nserver = \"http://h\"\ntoken = \"s3cret\"\n";
        let c: Config = toml::from_str(text).unwrap();
        assert_eq!(c.writing.token, Some(Secret("s3cret".into())));
        assert!(!format!("{c:?}").contains("s3cret"));
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        for bad in [
            "[writing]\ntoken = s3cret\n",
            "[writing]\ntoken = \"s3cret\n",
        ] {
            std::fs::write(&path, bad).unwrap();
            let e = Config::load(&path).unwrap_err();
            assert!(!e.contains("s3cret"), "{e}");
        }
        std::fs::write(&path, "[writing]\nserver = 12\n").unwrap();
        assert!(Config::load(&path).unwrap_err().contains("server = 12"));
    }

    #[test]
    fn parses_all_fields() {
        let c: Config = toml::from_str(
            "vault = \"~/org\"\nkeywords = \"TODO | DONE\"\ndefault_priority = \"B\"\ninbox = \"in.org\"\nignore = [\"a*\"]\n",
        )
        .unwrap();
        assert_eq!(c.vault.as_deref(), Some("~/org"));
        assert_eq!(c.ignore, ["a*"]);
        assert!(toml::from_str::<Config>("typo = 1").is_err());
    }

    #[test]
    fn capture_templates() {
        let c = Config::default();
        let keys: Vec<String> = c.templates().unwrap().into_iter().map(|t| t.key).collect();
        assert_eq!(keys, ["n", "t", "j"]);
        // S13 R1, R2: Note and TODO follow the open file, the journal doesn't.
        let follows: Vec<bool> = c
            .templates()
            .unwrap()
            .iter()
            .map(|t| t.follows_open_file)
            .collect();
        assert_eq!(follows, [true, true, false]);
        let c: Config = toml::from_str(
            "[[capture]]\nkey = \"a\"\n[[capture]]\nkey = \"b\"\nfile = \"x.org\"\n[[capture]]\nkey = \"c\"\ntarget = \"top\"\n",
        )
        .unwrap();
        let follows: Vec<bool> = c
            .templates()
            .unwrap()
            .iter()
            .map(|t| t.follows_open_file)
            .collect();
        assert_eq!(follows, [true, false, true]);
        let c: Config = toml::from_str(
            "inbox = \"in.org\"\n[[capture]]\nkey = \"p\"\ntarget = \"heading\"\nheading = \"Projects / Blossom\"\ntemplate = \"* %?\"\n[[capture]]\nkey = \"w\"\nname = \"Week\"\nfile = \"j.org\"\ntarget = \"datetree\"\ntree = \"week\"\n",
        )
        .unwrap();
        let t = c.templates().unwrap();
        assert_eq!(t[0].file, "in.org");
        assert_eq!(t[0].name, "p");
        assert!(
            !t[0].follows_open_file,
            "a heading target stays in its file"
        );
        assert_eq!(
            t[0].target,
            Target::Heading {
                id: None,
                path: vec!["Projects".into(), "Blossom".into()],
                first: false
            }
        );
        assert!(matches!(
            t[1].target,
            Target::Datetree {
                tree: TreeType::Week,
                ..
            }
        ));
        let bad: Config =
            toml::from_str("[[capture]]\nkey = \"x\"\ntarget = \"middle\"\n").unwrap();
        assert!(bad.templates().unwrap_err().contains("middle"));
        let bad: Config =
            toml::from_str("[[capture]]\nkey = \"x\"\ntarget = \"heading\"\n").unwrap();
        assert!(bad.templates().is_err());
    }

    #[test]
    fn contract_home() {
        let home = Path::new("/home/me");
        assert_eq!(
            contract_in(Path::new("/home/me/Notes"), Some(home)),
            "~/Notes"
        );
        assert_eq!(contract_in(Path::new("/home/me"), Some(home)), "~");
        assert_eq!(
            contract_in(Path::new("/home/meg/x"), Some(home)),
            "/home/meg/x"
        );
        assert_eq!(contract_in(Path::new("/srv/n"), None), "/srv/n");
        assert_eq!(expand(&contract(Path::new("/srv/n"))), Path::new("/srv/n"));
    }

    #[test]
    fn stable_hash() {
        assert_eq!(fnv1a(b""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(fnv1a(b"a"), 0xaf63_dc4c_8601_ec8c);
    }
}
