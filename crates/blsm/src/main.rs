//! `blsm`: the Blossom command-line tool.
//!
//! Every command first brings the search index up to date with the vault
//! (only changed files are re-read), so results always reflect the files.

mod output;
mod semantic;
mod summary;

use std::error::Error;
use std::fmt;
use std::path::PathBuf;
use std::process::ExitCode;

use blossom_core::{EditError, InsertAt, NewHeading};
use blossom_index::{MatchContext, NoteIndex, Query, SyncReport, agenda};
use blossom_semantic::VectorStore;
use blossom_vault::ops::HeadingRef;
use blossom_vault::{Vault, WriteError};
use chrono::NaiveDateTime;
use clap::{Parser, Subcommand};

use blossom_vault::config::{self, Config};

/// Search, agenda and capture for a folder of org files.
#[derive(Parser, Debug)]
#[command(name = "blsm", version, about)]
struct Cli {
    /// The vault folder (default: `vault` in the config file).
    #[arg(long, global = true, value_name = "DIR")]
    vault: Option<PathBuf>,
    /// The config file (default: ~/.config/blossom/config.toml).
    #[arg(long, global = true, value_name = "FILE")]
    config: Option<PathBuf>,
    /// Where to keep the search index (default: the platform cache folder).
    #[arg(long, global = true, value_name = "DIR")]
    index_dir: Option<PathBuf>,
    /// Print JSON instead of text.
    #[arg(long, global = true)]
    json: bool,
    /// Pretend it is this local time, `YYYY-MM-DDTHH:MM` (for tests).
    #[arg(long, global = true, hide = true, value_parser = parse_now)]
    now: Option<NaiveDateTime>,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand, Debug)]
enum Command {
    /// Search headings, and for plain words also the text before a file's
    /// first heading (Orgzly query syntax, e.g. `i.todo s.today t.work`).
    Search {
        /// Rank by meaning: plain words find headings about the same thing
        /// even in other words; filters such as `t.work` still narrow. Uses
        /// `[semantic]` in the config; the built-in English model (134 MB)
        /// is downloaded on first use.
        #[arg(long)]
        semantic: bool,
        /// With --semantic, how many headings to show.
        #[arg(long, default_value_t = 20, value_name = "N")]
        limit: usize,
        /// The query; several words are joined with spaces.
        query: Vec<String>,
    },
    /// Overdue, due soon, then each day: scheduled, deadline, repeats and events.
    Agenda {
        /// How many days, starting today.
        #[arg(long, default_value_t = 7)]
        days: u32,
        /// Include done items.
        #[arg(long)]
        all: bool,
        /// Extra query terms, e.g. `t.work`.
        query: Vec<String>,
    },
    /// Open tasks (any not-done keyword), optionally narrowed by a query.
    Todo {
        /// Extra query terms.
        query: Vec<String>,
    },
    /// Add a heading at the end of the inbox file, or capture with a template.
    Capture {
        /// The heading title; with a template, the text that goes where `%?` is.
        title: Vec<String>,
        /// Use the capture template with this key (see `[[capture]]` in the config).
        #[arg(long, short, conflicts_with_all = ["file", "keyword", "body"])]
        template: Option<String>,
        /// Answer a template prompt: `--set Title="Buy milk"` for `%^{Title}`.
        #[arg(long = "set", value_name = "PROMPT=TEXT", requires = "template")]
        answers: Vec<String>,
        /// Vault-relative file to add to (default: `inbox` in the config, else inbox.org).
        #[arg(long, short)]
        file: Option<String>,
        /// A TODO keyword for the new heading.
        #[arg(long, short)]
        keyword: Option<String>,
        /// Body text under the heading.
        #[arg(long, short)]
        body: Option<String>,
    },
    /// Import emails (.eml) and documents as notes: each file is copied
    /// into the vault and gets a heading (S20).
    Import {
        /// The files to import.
        #[arg(required = true)]
        files: Vec<std::path::PathBuf>,
        /// Vault-relative file to add to (default: the Import template's
        /// file, else `inbox` in the config, else inbox.org).
        #[arg(long, short)]
        file: Option<String>,
        /// The capture template to use, by key (default: `[import]
        /// template`, else the built-in entry).
        #[arg(long, short)]
        template: Option<String>,
        /// No summary: the link and title only.
        #[arg(long)]
        no_summary: bool,
        /// Don't read scans and pictures (OCR).
        #[arg(long)]
        no_ocr: bool,
    },
    /// Move a heading (`FILE:LINE`, any line of its section) to its archive location.
    Archive {
        /// The heading, e.g. `work.org:12`.
        at: String,
    },
    /// Move a heading under another heading (`FILE:LINE`) or to the end of a file (`FILE`).
    Refile {
        /// The heading to move, e.g. `inbox.org:3`.
        at: String,
        /// Where to: `projects.org:10` or `projects.org`.
        to: String,
    },
    /// Update the search index (it is also updated before every command).
    Index {
        /// Throw the index (and the semantic vectors) away and re-read every file.
        #[arg(long)]
        rebuild: bool,
    },
    /// List the vault's files with heading and open-task counts.
    Ls,
}

fn parse_now(s: &str) -> Result<NaiveDateTime, String> {
    NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M").map_err(|e| e.to_string())
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    // Older versions kept models and indexes elsewhere on macOS (S24 R4).
    for line in blossom_vault::config::move_old_folders() {
        eprintln!("blsm: {line}");
    }
    match run(cli) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("blsm: {e}");
            ExitCode::FAILURE
        }
    }
}

/// A plain message error.
#[derive(Debug)]
struct Message(String);

impl fmt::Display for Message {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl Error for Message {}

fn fail(msg: impl Into<String>) -> Box<dyn Error> {
    Box::new(Message(msg.into()))
}

/// Everything a command needs.
struct Session {
    vault: Vault,
    index: NoteIndex,
    ctx: MatchContext,
    config: Config,
    json: bool,
    report: SyncReport,
    index_dir: PathBuf,
}

fn open(cli: &Cli, rebuild: bool) -> Result<Session, Box<dyn Error>> {
    let config_path = cli.config.clone().or_else(config::default_path);
    let config = match &config_path {
        Some(p) => Config::load(p).map_err(fail)?,
        None => Config::default(),
    };
    let root = cli
        .vault
        .clone()
        .or_else(|| config.vault.as_deref().map(config::expand))
        .ok_or_else(|| {
            fail(format!(
                "no vault: pass --vault DIR or set `vault` in {}",
                config_path.map_or_else(|| "the config file".into(), |p| p.display().to_string())
            ))
        })?;
    let keywords = config.keywords();
    let vault = Vault::open(&root, keywords.clone(), &config.ignore)
        .map_err(|e| fail(format!("vault {}: {e}", root.display())))?;
    let index_dir = cli
        .index_dir
        .clone()
        .or_else(|| config::index_dir(&root))
        .ok_or_else(|| fail("no cache folder for the index; pass --index-dir DIR"))?;
    let settings = format!("{}|{}", keywords.active.join(" "), keywords.done.join(" "));
    let mut index = NoteIndex::open(&index_dir, &settings)?;
    if rebuild {
        index.clear()?;
        VectorStore::remove_all(&index_dir)?;
    }
    let report = index.sync(&vault)?;
    for c in &report.conflicts {
        eprintln!(
            "blsm: warning: {} has a Syncthing conflict copy {}",
            c.path, c.copy
        );
    }
    for (path, why) in &report.failed {
        eprintln!("blsm: warning: could not read {path}: {why}");
    }
    let now = cli
        .now
        .unwrap_or_else(|| chrono::Local::now().naive_local());
    let ctx = MatchContext {
        now,
        state_order: keywords.all().map(String::from).collect(),
        default_priority: config.default_priority.clone(),
    };
    Ok(Session {
        vault,
        index,
        ctx,
        config,
        json: cli.json,
        report,
        index_dir,
    })
}

fn run(cli: Cli) -> Result<(), Box<dyn Error>> {
    let rebuild = matches!(cli.command, Command::Index { rebuild: true });
    let mut s = open(&cli, rebuild)?;
    match cli.command {
        Command::Search {
            query,
            semantic: true,
            limit,
        } => semantic::search(&s, &query.join(" "), limit),
        Command::Search { query, .. } => {
            let q = Query::parse(&query.join(" "));
            let hits = s.index.search_with_intros(&q, &s.ctx)?;
            if let Some(days) = q.agenda_days {
                output::agenda(
                    &blossom_index::matcher::agenda(&hits, s.ctx.now.date(), days),
                    s.json,
                )
            } else {
                output::notes(&hits, s.json)
            }
        }
        Command::Agenda { days, all, query } => {
            let notes = if query.is_empty() {
                s.index.all()?
            } else {
                s.index.search(&Query::parse(&query.join(" ")), &s.ctx)?
            };
            let opts = agenda::Options {
                today: s.ctx.now.date(),
                days,
                warning_days: s.config.warning_days(),
                include_done: all,
            };
            output::agenda_view(&agenda::build(&notes, &opts), opts.today, s.json)
        }
        Command::Todo { query } => {
            let q = Query::parse(&format!("it.todo {}", query.join(" ")));
            output::notes(&s.index.search(&q, &s.ctx)?, s.json)
        }
        Command::Capture {
            title,
            template: Some(key),
            answers,
            ..
        } => capture_template(&mut s, &key, &answers, &title.join(" ")),
        Command::Capture {
            title,
            file,
            keyword,
            body,
            ..
        } => {
            if title.is_empty() {
                return Err(fail("capture needs a title (or --template KEY)"));
            }
            capture(&mut s, &title.join(" "), file, keyword, body)
        }
        Command::Import {
            files,
            file,
            template,
            no_summary,
            no_ocr,
        } => import(
            &mut s,
            &files,
            file,
            template.as_deref(),
            (!no_summary, !no_ocr),
        ),
        Command::Archive { at } => {
            let h = heading_at(&s.vault, &at)?;
            let out = s
                .vault
                .archive(&h, s.config.archive_location(), s.ctx.now)?;
            s.index.sync(&s.vault)?;
            output::moved(&out, s.json)
        }
        Command::Refile { at, to } => {
            let h = heading_at(&s.vault, &at)?;
            let (file, target) = if to.contains(':') {
                let t = heading_at(&s.vault, &to)?;
                (t.path.clone(), Some(t))
            } else {
                (to.clone(), None)
            };
            let out = s.vault.refile(&h, &file, target.as_ref())?;
            s.index.sync(&s.vault)?;
            output::moved(&out, s.json)
        }
        Command::Index { .. } => output::sync_report(&s.report, s.json),
        Command::Ls => output::files(&s.vault.list()?, &s.index.all()?, s.json),
    }
}

#[derive(Debug)]
enum CaptureError {
    Edit(EditError),
    Write(WriteError),
}

impl fmt::Display for CaptureError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CaptureError::Edit(e) => write!(f, "{e}"),
            CaptureError::Write(WriteError::Stale { .. }) => {
                f.write_str("the file changed while capturing; nothing was written, try again")
            }
            CaptureError::Write(e) => write!(f, "{e}"),
        }
    }
}

impl Error for CaptureError {}

impl From<WriteError> for CaptureError {
    fn from(e: WriteError) -> Self {
        CaptureError::Write(e)
    }
}

/// The largest file imported (S20 R16).
const IMPORT_LIMIT: u64 = 100 * 1024 * 1024;

/// `blsm import`: each file stored and filed, with its summary unless
/// `no_summary`, at the bottom of `file` or where the Import template says;
/// one imported before is reported and skipped (S20 R4, R9, R10).
fn import(
    s: &mut Session,
    files: &[std::path::PathBuf],
    file: Option<String>,
    template: Option<&str>,
    (summaries, ocr): (bool, bool),
) -> Result<(), Box<dyn Error>> {
    use blossom_core::capture::Target;
    use blossom_vault::ops::OpError;
    let template = match template {
        Some(key) => Some(
            s.config
                .templates()?
                .into_iter()
                .find(|t| t.key == key)
                .ok_or_else(|| fail(format!("no capture template has the key {key:?}")))?,
        ),
        None => s.config.import_template()?,
    };
    let path = file
        .or_else(|| template.as_ref().map(|t| t.file.clone()))
        .unwrap_or_else(|| s.config.inbox());
    if std::path::Path::new(&path)
        .extension()
        .is_none_or(|e| e != "org")
    {
        return Err(fail(format!("{path}: import target must be an .org file")));
    }
    let mut writer = if summaries {
        summary::Writer::new(&s.config, &s.index)?
    } else {
        None
    };
    let reader = if ocr {
        summary::scan_reader(&s.config)
    } else {
        None
    };
    for f in files {
        let shown = f.display();
        let size = std::fs::metadata(f)
            .map_err(|e| fail(format!("{shown}: {e}")))?
            .len();
        if size > IMPORT_LIMIT {
            return Err(fail(format!("{shown}: larger than 100 MB; not imported")));
        }
        let bytes = std::fs::read(f).map_err(|e| fail(format!("{shown}: {e}")))?;
        let name = f
            .file_name()
            .map_or_else(|| "file".to_string(), |n| n.to_string_lossy().into_owned());
        let folder = s.config.attachments_folder().to_string();
        let p = match s
            .vault
            .prepare_import(&path, &folder, &name, &bytes, s.ctx.now)
        {
            Err(OpError::AlreadyImported { path: at, line, .. }) => {
                eprintln!("blsm: {shown}: imported before, {at}:{}", line + 1);
                continue;
            }
            Err(e) => return Err(e.into()),
            Ok(p) => p,
        };
        let (entry, target) = match &template {
            Some(t) => (
                p.with_template(&t.template, s.ctx.now).text,
                t.target.clone(),
            ),
            None => (p.entry.clone(), Target::Bottom),
        };
        let mut text = p.text.trim().to_string();
        let mut entry = entry;
        if let (Some(engine), Some(pages)) = (&reader, &p.scan) {
            let cache = s.index_dir.join("text").join(format!("{}.txt", p.sha256));
            match summary::read_scan(engine, pages, &bytes, &cache) {
                Ok(t) if !t.is_empty() => {
                    entry = blossom_vault::without_scan_note(&entry);
                    if !text.is_empty() {
                        text.push_str("\n\n");
                    }
                    text.push_str(&t);
                }
                Ok(_) => eprintln!("blsm: {shown}: no readable text in the scan"),
                Err(e) => eprintln!("blsm: {shown}: the scan wasn't read: {e}"),
            }
        }
        let summary = match writer.as_mut() {
            Some(w) if !text.is_empty() => w
                .summarise(&p.title, &text)
                .inspect_err(|e| eprintln!("blsm: {shown}: no summary: {e}"))
                .ok(),
            _ => None,
        };
        let entry = match summary {
            Some(sum) => blossom_vault::with_summary(&entry, &sum.text, &sum.tags),
            None => blossom_vault::without_summary_mark(&entry),
        };
        let out = s
            .vault
            .capture(&path, &target, &entry, s.ctx.now.date())
            .inspect_err(|_| s.vault.discard_import(&p.written))?;
        output::moved(&out, s.json)?;
    }
    s.index.sync(&s.vault)?;
    Ok(())
}

fn capture(
    s: &mut Session,
    title: &str,
    file: Option<String>,
    keyword: Option<String>,
    body: Option<String>,
) -> Result<(), Box<dyn Error>> {
    let path = file.unwrap_or_else(|| s.config.inbox());
    if std::path::Path::new(&path)
        .extension()
        .is_none_or(|e| e != "org")
    {
        return Err(fail(format!("{path}: capture target must be an .org file")));
    }
    let new = NewHeading {
        title: title.to_string(),
        keyword,
        created: Some(s.ctx.now),
        body,
        ..NewHeading::default()
    };
    let line = s.vault.edit(&path, |doc| {
        let index = doc
            .insert_heading(InsertAt::LastTopLevel, &new)
            .map_err(CaptureError::Edit)?;
        let start = doc.heading(index).map_or(0, |h| h.spans.line.start);
        Ok::<usize, CaptureError>(doc.text()[..start].matches('\n').count() + 1)
    })?;
    s.index.sync(&s.vault)?;
    output::captured(&path, line, s.json)
}

/// Parses `FILE:LINE` and finds the heading whose section holds that line.
fn heading_at(vault: &Vault, at: &str) -> Result<HeadingRef, Box<dyn Error>> {
    let (path, line) = at
        .rsplit_once(':')
        .and_then(|(p, l)| Some((p, l.parse::<usize>().ok()?)))
        .ok_or_else(|| fail(format!("{at}: expected FILE:LINE, e.g. work.org:12")))?;
    let (doc, _) = vault
        .document(path)
        .map_err(|e| fail(format!("{path}: {e}")))?;
    let text = doc.text();
    // Line N starts after the (N-1)th line break; a line past the end is an
    // error, not the top of the file.
    let offset = if line <= 1 {
        Some(0)
    } else {
        text.match_indices('\n')
            .nth(line - 2)
            .map(|(i, _)| i + 1)
            .filter(|&i| i < text.len())
    };
    let offset =
        offset.ok_or_else(|| fail(format!("{at}: the file has {} lines", text.lines().count())))?;
    let h = doc
        .headings()
        .iter()
        .rev()
        .find(|h| h.spans.line.start <= offset)
        .filter(|h| offset < h.spans.section_end.max(h.spans.line.end))
        .ok_or_else(|| fail(format!("{at}: no heading there")))?;
    Ok(HeadingRef {
        path: path.to_string(),
        index: h.index,
        title: h.title.clone(),
    })
}

fn capture_template(
    s: &mut Session,
    key: &str,
    answers: &[String],
    text: &str,
) -> Result<(), Box<dyn Error>> {
    use blossom_core::capture;
    let templates = s.config.templates().map_err(fail)?;
    let Some(t) = templates.iter().find(|t| t.key == key) else {
        let keys: Vec<&str> = templates.iter().map(|t| t.key.as_str()).collect();
        return Err(fail(format!(
            "no capture template {key:?}; there are: {}",
            keys.join(", ")
        )));
    };
    let mut ctx = capture::Context {
        now: s.ctx.now,
        ..capture::Context::default()
    };
    for a in answers {
        let (q, v) = a
            .split_once('=')
            .ok_or_else(|| fail(format!("--set {a}: expected PROMPT=TEXT")))?;
        ctx.answers.push((q.to_string(), v.to_string()));
    }
    let missing: Vec<String> = capture::prompts(&t.template)
        .into_iter()
        .filter(|p| !ctx.answers.iter().any(|(q, _)| q == p))
        .collect();
    if !missing.is_empty() {
        return Err(fail(format!(
            "template {key:?} asks for {}; pass --set {}=...",
            missing.join(", "),
            missing[0]
        )));
    }
    let e = capture::expand(&t.template, &ctx);
    let entry = format!("{}{text}{}", &e.text[..e.cursor], &e.text[e.cursor..]);
    let out = s
        .vault
        .capture(&t.file, &t.target, &entry, s.ctx.now.date())?;
    s.index.sync(&s.vault)?;
    output::captured(&out.path, out.line, s.json)
}
