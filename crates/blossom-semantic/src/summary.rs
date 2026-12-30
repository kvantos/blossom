//! Summaries and tags for imported files (S20 R5, R6, R15): which model,
//! the prompt, the form its answer takes, and reading it (S36 R7, R9).
//! Running a built-in model needs the `builtin-model` feature
//! (`llama.rs`); this part is always there so settings can be shown
//! without it.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use crate::chat::{Chat, Request};
use crate::model::ModelFile;
use crate::parts::tokens;
use crate::{SemanticError, ServerSettings};

/// A built-in model for summaries and answers, a GGUF file (`Q4_K_M`).
/// Chosen by the summary bake-off (S20 design): stable summaries first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SummaryModel {
    /// SmolLM3-3B, the default before 0.6.3: ~1.9 GB, writes in the document's
    /// language, Apache-2.0.
    SmolLm3,
    /// LFM2-2.6B: ~1.6 GB, the most detailed in English, LFM Open License.
    Lfm2,
    /// Gemma 4 E2B, the default: ~3.1 GB, the fastest and most languages, Apache-2.0
    /// (S36 R5).
    Gemma4,
}

/// A file of a summary model and the repository it comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SummaryFile {
    /// The Hugging Face repository.
    pub repo: &'static str,
    /// Its pinned commit.
    pub revision: &'static str,
    /// The file, pinned.
    pub file: ModelFile,
}

impl SummaryFile {
    /// The folder of its pinned revision on Hugging Face.
    #[must_use]
    pub fn base(&self) -> String {
        format!(
            "https://huggingface.co/{}/resolve/{}",
            self.repo, self.revision
        )
    }

    /// Where to download exactly this file (S26 R2a).
    #[must_use]
    pub fn url(&self) -> String {
        format!("{}/{}", self.base(), self.file.name)
    }
}

impl SummaryModel {
    /// Every built-in summary model, the default first.
    pub const ALL: [SummaryModel; 3] = [
        SummaryModel::Gemma4,
        SummaryModel::SmolLm3,
        SummaryModel::Lfm2,
    ];

    /// The model used when none is chosen: Gemma 4, or `SmolLM3` (the
    /// default before) when that is the one already in `data_dir`, so an
    /// update never asks for another download (S36 R5).
    #[must_use]
    pub fn unchosen(data_dir: Option<&Path>) -> SummaryModel {
        let there = |m: SummaryModel| data_dir.is_some_and(|d| m.is_downloaded(d));
        if there(SummaryModel::SmolLm3) && !there(SummaryModel::Gemma4) {
            SummaryModel::SmolLm3
        } else {
            SummaryModel::Gemma4
        }
    }

    /// The config name.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            SummaryModel::SmolLm3 => "smollm3",
            SummaryModel::Lfm2 => "lfm2",
            SummaryModel::Gemma4 => "gemma4",
        }
    }

    /// The model for a config name.
    #[must_use]
    pub fn from_name(name: &str) -> Option<SummaryModel> {
        SummaryModel::ALL
            .into_iter()
            .find(|m| m.name().eq_ignore_ascii_case(name.trim()))
    }

    /// The name shown in Settings.
    #[must_use]
    pub fn display_name(self) -> &'static str {
        match self {
            SummaryModel::SmolLm3 => "SmolLM3 3B",
            SummaryModel::Lfm2 => "LFM2 2.6B",
            SummaryModel::Gemma4 => "Gemma 4 E2B",
        }
    }

    /// What it is good at, shown in Settings after its name.
    #[must_use]
    pub fn about(self) -> &'static str {
        match self {
            SummaryModel::SmolLm3 => "steady summaries in the document's own language",
            SummaryModel::Lfm2 => "the most detailed summaries, in English",
            SummaryModel::Gemma4 => "the fastest, and good at over 100 languages",
        }
    }

    /// Its licence, shown in Settings: whoever downloads it accepts it
    /// (S20 R15).
    #[must_use]
    pub fn licence(self) -> (&'static str, &'static str) {
        match self {
            SummaryModel::SmolLm3 => (
                "Apache-2.0",
                "https://huggingface.co/HuggingFaceTB/SmolLM3-3B",
            ),
            SummaryModel::Lfm2 => (
                "LFM Open License v1.0 (free under $10M a year in company revenue)",
                "https://huggingface.co/LiquidAI/LFM2-2.6B/blob/main/LICENSE",
            ),
            SummaryModel::Gemma4 => ("Apache-2.0", "https://huggingface.co/google/gemma-4-E2B-it"),
        }
    }

    /// Its file, pinned; the tokenizer is inside (S36 R6).
    #[must_use]
    pub fn file(self) -> SummaryFile {
        match self {
            SummaryModel::SmolLm3 => SummaryFile {
                repo: "unsloth/SmolLM3-3B-GGUF",
                revision: "a7bc17204c8a326d6bd6e466e076959eddae2025",
                file: ModelFile {
                    name: "SmolLM3-3B-Q4_K_M.gguf",
                    size: 1_915_306_528,
                    sha256: "4de907d2d388a5508fb7cb443a06effe14cce3518b0a78d3bdd9e74d9edce989",
                },
            },
            SummaryModel::Lfm2 => SummaryFile {
                repo: "LiquidAI/LFM2-2.6B-GGUF",
                revision: "a759abdc5955d4ca97763e5cb7ff3940589ba898",
                file: ModelFile {
                    name: "LFM2-2.6B-Q4_K_M.gguf",
                    size: 1_563_668_704,
                    sha256: "384bc877b6c37064982f96885bef69e4475919f5969218ed4e3b9399ae0340df",
                },
            },
            SummaryModel::Gemma4 => SummaryFile {
                repo: "unsloth/gemma-4-E2B-it-GGUF",
                revision: "0314792d7f1f7e229411f620751375812bb9faf2",
                file: ModelFile {
                    name: "gemma-4-E2B-it-Q4_K_M.gguf",
                    size: 3_106_738_272,
                    sha256: "740185b21d22ceb83a11c3aa62ad5842ef32c70f6096d756bbee85a1e4ec34b8",
                },
            },
        }
    }

    /// Where its file lives under the data folder.
    #[must_use]
    pub fn dir(self, data_dir: &Path) -> PathBuf {
        data_dir.join("models").join(format!(
            "summary-{}-{}",
            self.name(),
            &self.file().revision[..7]
        ))
    }

    /// Download size in bytes.
    #[must_use]
    pub fn download_size(self) -> u64 {
        self.file().file.size
    }

    /// Download size in MB, rounded.
    #[must_use]
    pub fn download_mb(self) -> u64 {
        (self.download_size() + 500_000) / 1_000_000
    }

    /// Whether its file is present with its pinned size.
    #[must_use]
    pub fn is_downloaded(self, data_dir: &Path) -> bool {
        let f = self.file().file;
        std::fs::metadata(self.dir(data_dir).join(f.name))
            .is_ok_and(|m| m.is_file() && m.len() == f.size)
    }
}

/// What makes summaries, from `[import] summary`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Summarizer {
    /// A built-in model.
    Builtin(SummaryModel),
    /// An OpenAI-compatible server (`POST {url}/chat/completions`).
    Server(ServerSettings),
    /// No summaries: the link and title only.
    Off,
}

/// The default chat model for a server: a small one Ollama has.
pub const DEFAULT_CHAT_MODEL: &str = "gemma3:4b";

impl Summarizer {
    /// The choice in `[import]`: `summary = "gemma4"`, `smollm3`,
    /// `lfm2`, `server` (with `server`, `server_model`,
    /// `api_key_env`) or `off`; without one, what
    /// [`SummaryModel::unchosen`] finds in `data_dir`.
    ///
    /// # Errors
    ///
    /// For an unknown name, or an `api_key_env` that isn't set.
    pub fn from_config(
        c: &blossom_vault::config::ImportConfig,
        data_dir: Option<&Path>,
    ) -> Result<Summarizer, String> {
        let Some(name) = c.summary.as_deref().map(str::trim) else {
            return Ok(Summarizer::Builtin(SummaryModel::unchosen(data_dir)));
        };
        if let Some(m) = SummaryModel::from_name(name) {
            return Ok(Summarizer::Builtin(m));
        }
        if name.eq_ignore_ascii_case("off") {
            return Ok(Summarizer::Off);
        }
        if name.eq_ignore_ascii_case("server") {
            let api_key =
                match c.api_key_env.as_deref() {
                    Some(var) => Some(std::env::var(var).map_err(|_| {
                        format!("[import] api_key_env: the variable {var} isn't set")
                    })?),
                    None => None,
                };
            return Ok(Summarizer::Server(ServerSettings {
                url: c
                    .server
                    .clone()
                    .unwrap_or_else(|| crate::DEFAULT_URL.into()),
                model: c
                    .server_model
                    .clone()
                    .unwrap_or_else(|| DEFAULT_CHAT_MODEL.into()),
                api_key,
            }));
        }
        Err(format!(
            "[import] summary: unknown \"{name}\" (gemma4, smollm3, lfm2, server or off)"
        ))
    }
}

/// What a document is about (S36 R7), and its tags.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Summary {
    /// A few sentences: what it is, who it is from, what was concluded.
    pub text: String,
    /// Key points; may be empty.
    pub points: Vec<String>,
    /// What there is to do, with who and by when; may be empty.
    pub actions: Vec<String>,
    /// Three to five tags, the vault's own first (S20 R5).
    pub tags: Vec<String>,
}

impl Summary {
    /// The summary as it goes into the note, in Org.
    #[must_use]
    pub fn org(&self) -> String {
        let mut out = String::new();
        if !self.text.is_empty() {
            let _ = write!(out, "*Summary:* {}", self.text);
        }
        for (label, box_, items) in [
            ("Key points", "", &self.points),
            ("Action items", "[ ] ", &self.actions),
        ] {
            if items.is_empty() {
                continue;
            }
            if !out.is_empty() {
                out.push_str("\n\n");
            }
            let _ = write!(out, "*{label}*");
            for i in items {
                let _ = write!(out, "\n- {box_}{i}");
            }
        }
        out
    }
}

/// How much of the document the model reads, in characters (about 2,000
/// tokens of English).
pub const READ_CHARS: usize = 8_000;

/// The most the document may take, in tokens, so that it, the
/// instructions and the answer fit in what a model reads.
const READ_TOKENS: f32 = 2_800.0;

/// At most this many tokens are written.
const MOST: usize = 600;

/// At most this many key points, and action items.
const ITEMS: usize = 6;

/// At most this many of the vault's tags are offered to the model.
const OFFERED_TAGS: usize = 60;

const SYSTEM: &str = "You summarise documents for a personal notes app. You use only what the \
                      document says. You answer briefly and only in the form asked for.";

/// The form [`prompt`] asks for, which a built-in model can't leave.
const GRAMMAR: &str = r#"root ::= "Summary: " text "\n\nKey points:\n" items "\nAction items:\n" items "\nTags: " tags
items ::= "None\n" | ("- " item "\n"){1,6}
text ::= [^\n]{1,900}
item ::= [^\n]{1,220}
tags ::= [^\n]{1,120}
"#;

/// Who wrote an email to whom, from the lines an import puts before it.
/// Small models mix them up otherwise, and give the sender the reader's
/// tasks. `None` when it went to several: any of them may be meant.
fn people(text: &str) -> Option<(&str, &str)> {
    let mut lines = text.lines();
    let mut name = |label: &str| {
        let who = lines.next()?.strip_prefix(label)?;
        if who.contains(',') {
            return None;
        }
        let who = who.split('<').next()?.trim().trim_matches('"');
        (!who.is_empty()).then_some(who)
    };
    Some((name("From: ")?, name("To: ")?))
}

/// Which language `text` is in, as far as its letters tell. Small models
/// slip into English when only told to keep to the document's language.
fn language(text: &str) -> &'static str {
    let letters = text.chars().filter(|c| c.is_alphabetic()).count();
    let mostly = |of: &dyn Fn(char) -> bool| text.chars().filter(|c| of(*c)).count() * 3 > letters;
    if mostly(&|c| ('\u{400}'..='\u{4ff}').contains(&c)) {
        if text.contains(['і', 'ї', 'є', 'ґ']) {
            "Ukrainian"
        } else if text.contains(['ы', 'э', 'ё']) {
            "Russian"
        } else {
            "its Cyrillic letters"
        }
    } else if mostly(&|c| ('\u{3040}'..='\u{30ff}').contains(&c)) {
        "Japanese"
    } else if mostly(&|c| ('\u{ac00}'..='\u{d7a3}').contains(&c)) {
        "Korean"
    } else if mostly(&|c| ('\u{4e00}'..='\u{9fff}').contains(&c)) {
        "Chinese"
    } else {
        "the language of the document"
    }
}

/// The message asking for a summary of `text`, titled `title`, with the
/// vault's `tags` (most used first) to choose from. The document comes
/// first and the instructions after it, which small models follow better.
#[must_use]
pub fn prompt(title: &str, text: &str, tags: &[String]) -> String {
    let mut user = String::from("<document>\n");
    if !title.trim().is_empty() {
        user.push_str("Title: ");
        user.push_str(title.trim());
        user.push_str("\n\n");
    }
    user.push_str(&read(text));
    user.push_str(
        "\n</document>\n\nSummarise the document above in its own language.\n\
         Summary: 2 to 4 sentences in your own words: what it is all about, who it is from or \
         about, and what was decided or concluded, if anything.\n\
         Key points: up to 6 short facts worth remembering (amounts, dates, names, decisions) \
         that the summary doesn't already say.\n\
         Action items: only what the document asks someone to do or someone promises to do, \
         each as \"who: what, by when\"; None when there is nothing to do. In a letter or \
         email, \"you\" and \"please\" speak to the person written to, \"I\" and \"we\" are the \
         sender.\n\
         Tags: 3 to 5 single lowercase words.",
    );
    if let Some((from, to)) = people(text) {
        let _ = write!(
            user,
            " This email is from {from} to {to}: what it asks for is for {to} to do, \
             not for {from}."
        );
    }
    if !tags.is_empty() {
        let offered: Vec<&str> = tags.iter().take(OFFERED_TAGS).map(String::as_str).collect();
        user.push_str(" Prefer tags from this list when they fit: ");
        user.push_str(&offered.join(", "));
        user.push('.');
    }
    user.push_str(
        "\n\nAnswer in exactly this form:\nSummary: <sentences>\n\nKey points:\n- <fact>\n\n\
         Action items:\n- <who: what, by when>\n\nTags: <tag>, <tag>, <tag>\n\n\
         Keep the labels as they are. Write everything after them in ",
    );
    user.push_str(language(text));
    user.push('.');
    user
}

/// What the model reads of `text`: all of it, or when it is long its first
/// three quarters and its end, where conclusions are.
fn read(text: &str) -> String {
    let text = text.trim();
    let mut most = READ_CHARS;
    let size = tokens(text.get(..text.len().min(1 << 16)).unwrap_or(text));
    let chars = text.chars().count();
    if size > READ_TOKENS {
        // Chinese or Russian: fewer characters make as many tokens.
        #[allow(
            clippy::cast_precision_loss,
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss
        )] // a rough share of at most some 65,000
        let fit = (chars.min(1 << 16) as f32 * READ_TOKENS / size) as usize;
        most = most.min(fit);
    }
    if chars <= most {
        return text.to_string();
    }
    let end = text
        .char_indices()
        .rev()
        .nth(most / 4)
        .map_or(0, |(i, _)| i);
    let end = &text[end..];
    let end = end.split_once(char::is_whitespace).map_or(end, |(_, e)| e);
    format!("{}\n[…]\n{end}", head(text, most * 3 / 4))
}

/// The first `n` characters of `text` (at a word break when there is one
/// near).
fn head(text: &str, n: usize) -> &str {
    let Some((cut, _)) = text.char_indices().nth(n) else {
        return text;
    };
    let text = &text[..cut];
    match text.rfind(char::is_whitespace) {
        Some(at) if at > cut * 9 / 10 => &text[..at],
        _ => text,
    }
}

/// Where a line of an answer belongs.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Section {
    Text,
    Points,
    Actions,
    Tags,
}

/// Reads a model's answer: the summary, points and action items, and the
/// tags, the vault's `tags` first (spelled as in the vault), then at most
/// two new ones, five in all (S20 R5). Lines out of the form count as the
/// summary's.
#[must_use]
pub fn parse(answer: &str, tags: &[String]) -> Summary {
    let mut answer = answer.replace("**", "");
    // "Tags:" at the end of the summary's line starts a line of its own.
    for label in ["Tags:", "tags:", "TAGS:"] {
        answer = answer.replace(&format!(" {label}"), &format!("\n{label}"));
    }
    let mut out = Summary::default();
    let mut proposed = Vec::new();
    let mut section = Section::Text;
    for line in answer.lines() {
        let mut line = line.trim().trim_start_matches('#').trim_start();
        for (label, s) in [
            ("summary", Section::Text),
            ("key points", Section::Points),
            ("action items", Section::Actions),
            ("tags", Section::Tags),
        ] {
            if let Some(rest) = after_label(line, label) {
                (line, section) = (rest, s);
                break;
            }
        }
        match section {
            Section::Text => {
                if !line.is_empty() {
                    if !out.text.is_empty() {
                        out.text.push(' ');
                    }
                    out.text.push_str(line);
                }
            }
            Section::Points => out.points.extend(item(line)),
            Section::Actions => out.actions.extend(item(line)),
            Section::Tags => proposed.extend(
                line.split([',', ';', ' '])
                    .map(clean_tag)
                    .filter(|t| !t.is_empty()),
            ),
        }
    }
    out.text = sentences(&out.text, 5);
    for items in [&mut out.points, &mut out.actions] {
        let mut seen = std::collections::HashSet::new();
        items.retain(|i| seen.insert(i.to_lowercase()));
        items.truncate(ITEMS);
    }
    out.tags = choose_tags(&proposed, tags);
    out
}

/// What follows `label:` at the start of `line`, any case.
fn after_label<'a>(line: &'a str, label: &str) -> Option<&'a str> {
    let start = line.get(..label.len())?;
    let rest = line[label.len()..].trim_start();
    if !start.eq_ignore_ascii_case(label) {
        return None;
    }
    if rest.is_empty() {
        return Some(rest);
    }
    rest.strip_prefix(':').map(str::trim)
}

/// A list's line without its bullet or box; `None` for an empty one and
/// for "None".
fn item(line: &str) -> Option<String> {
    let t = line.trim_start_matches(['-', '*', '•', '+']).trim_start();
    let t = t.strip_prefix("[ ]").unwrap_or(t).trim();
    let bare = t.trim_end_matches('.').to_lowercase();
    let nothing = ["", "none", "n/a", "no action items", "нет", "无"];
    (!nothing.contains(&bare.as_str())).then(|| t.to_string())
}

/// At most `n` sentences of `text`.
fn sentences(text: &str, n: usize) -> String {
    let mut count = 0;
    for (i, c) in text.char_indices() {
        if matches!(c, '.' | '!' | '?' | '。' | '！' | '？')
            && text[i + c.len_utf8()..]
                .chars()
                .next()
                .is_none_or(char::is_whitespace)
        {
            count += 1;
            if count == n {
                return text[..i + c.len_utf8()].to_string();
            }
        }
    }
    text.trim().to_string()
}

/// A tag as Org allows it: letters, digits, `_` and `@`; lower case.
#[must_use]
pub fn clean_tag(tag: &str) -> String {
    let t: String = tag
        .trim()
        .trim_start_matches('#')
        .chars()
        .map(|c| if c == '-' || c == ' ' { '_' } else { c })
        .filter(|c| c.is_alphanumeric() || *c == '_' || *c == '@')
        .flat_map(char::to_lowercase)
        .collect();
    let t = t.trim_matches('_');
    if t.chars().count() > 24 || t.chars().all(|c| c.is_ascii_digit()) {
        String::new()
    } else {
        t.to_string()
    }
}

/// The vault's tags among `proposed` first, then at most two new ones;
/// five at most, each once.
fn choose_tags(proposed: &[String], vault: &[String]) -> Vec<String> {
    let mut known = Vec::new();
    let mut new = Vec::new();
    for p in proposed {
        if let Some(v) = vault.iter().find(|v| v.eq_ignore_ascii_case(p)) {
            if !known.contains(v) {
                known.push(v.clone());
            }
        } else if !new.contains(p) && !["tag", "tags", "none"].contains(&p.as_str()) {
            new.push(p.clone());
        }
    }
    new.truncate(2);
    known.truncate(5 - new.len().min(2));
    known.extend(new);
    known.truncate(5);
    known
}

/// Asks `by` for a summary of `text` (titled `title`), with tags chosen
/// from `tags` first. `stop` is asked while it is written.
///
/// # Errors
///
/// When it can't be asked, fails, or `stop` says so.
pub fn summarise(
    by: &dyn Chat,
    title: &str,
    text: &str,
    tags: &[String],
    stop: &dyn Fn() -> bool,
) -> Result<Summary, SemanticError> {
    let answer = by.chat(
        &Request {
            system: SYSTEM,
            user: &prompt(title, text, tags),
            grammar: GRAMMAR,
            most: MOST,
        },
        &mut |_| {},
        stop,
    )?;
    Ok(parse(&answer, tags))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// The summary test set (S20 design): a title, a document, and words of
    /// which a good summary names at least one.
    #[cfg_attr(not(feature = "builtin-model"), allow(dead_code))] // real-model tests
    pub(crate) const SET: &[(&str, &str, &[&str])] = &[
        (
            "Invoice 2026-114",
            "ACME Hosting GmbH\nHauptstrasse 12, 10115 Berlin\n\nINVOICE No. 2026-114\n\
             Date: 31 October 2026\nCustomer: Sergio Kvyato\n\nDescription Qty Amount\n\
             Virtual server M, October 2026 1 EUR 840.00\nSupport package 4 hours EUR 400.00\n\
             Total due EUR 1,240.00\n\nPlease pay by bank transfer within 14 days to \
             IBAN DE12 3456 7890 1234 5678 90. Thank you for your business.",
            &["invoice", "acme", "1,240", "1240"],
        ),
        (
            "Allotment rules",
            "Greenfield Allotment Society\n\nRules for plot holders, 2027 season\n\n\
             1. Each plot must be cultivated: at least three quarters of it should grow \
             fruit, vegetables or flowers.\n2. Hoses may only be used after 6 pm, and \
             never during a hosepipe ban.\n3. Bonfires are not allowed between April and \
             September.\n4. The annual rent of £45 is due by 1 March. Plots unpaid by \
             1 April will be offered to the waiting list.\n5. Paths between plots are \
             shared and must be kept clear.",
            &["allotment", "plot", "rules"],
        ),
        (
            "Re: Q3 contract renewal",
            "Hi Sergio,\n\nthanks for the call yesterday. As discussed, we are happy to \
             renew the support contract for another 12 months from 1 January 2027. The \
             monthly fee stays at EUR 2,000, but response time for critical issues goes \
             down from 8 to 4 hours. I have attached the revised contract; please sign \
             and return it by 15 December.\n\nBest regards,\nAnna Weber\nAccount \
             Manager, Northwind Ltd",
            &["contract", "renew"],
        ),
        (
            "Load of the 2025 file",
            "From: Olga Petrova <olga@example.com>\nTo: Sergio Kvyato\nDate: Monday, \
             2026-12-28\n\nHi Sergio,\n\nto sum up today's call: we keep four columns in the \
             crosswalk table, source code, target code, valid from and owner. The 2025 \
             file goes in first, the 2024 one is not needed any more. Could you send me \
             the mapping rules by 8 January? I will ask Tom to open the test database \
             this week.\n\nOlga",
            &["crosswalk", "column", "mapping"],
        ),
        (
            "Office closed on Friday",
            "From: Office <office@example.com>\nTo: all@example.com\nDate: Tuesday, \
             2026-12-15\n\nHello everyone,\n\nthe office was closed last Friday because of \
             a water leak on the second floor. It has been repaired and everything is \
             open again as usual.\n\nHave a good week!",
            &["office", "leak"],
        ),
        (
            "Перенос совещания",
            "From: Мария Иванова <maria@example.com>\nTo: Sergio Kvyato\nDate: Wednesday, \
             2026-12-16\n\nДобрый день!\n\nСовещание по бюджету переносится с четверга на \
             пятницу, 18 декабря, в 11:00, переговорная 3. Бюджет на 2027 год утвердили в \
             размере 4,2 млн рублей. Пожалуйста, пришлите свои замечания к смете до вечера \
             четверга.\n\nМария",
            &["совещани", "бюджет"],
        ),
        (
            "Appointment confirmation",
            "City Dental Practice\n\nDear Mr Kvyato,\n\nThis letter confirms your \
             appointment with Dr Patel for a check-up and cleaning on Tuesday \
             12 January 2027 at 9:30. Please arrive ten minutes early and bring a list \
             of any medicines you take. If you cannot attend, tell us at least 24 hours \
             before, or a fee of £30 is charged.\n\nKind regards,\nReception",
            &["dental", "dentist", "appointment"],
        ),
        (
            "Booking confirmation",
            "Hotel Alpenblick, Innsbruck\n\nBooking number 88412\nGuest: Sergio Kvyato\n\
             Arrival: Friday 19 February 2027, from 15:00\nDeparture: Monday \
             22 February 2027, by 11:00\nRoom: double room with balcony, breakfast \
             included\nPrice: EUR 486.00 for 3 nights, paid at the hotel.\nFree \
             cancellation until 12 February 2027.",
            &["hotel", "booking", "innsbruck", "alpenblick"],
        ),
        (
            "Письмо от управляющей компании",
            "Уважаемые жильцы дома № 14 по улице Садовой!\n\n\
             Сообщаем, что с 3 по 7 марта 2027 года в доме будет отключена горячая вода \
             в связи с плановой заменой труб в подвале. Работы проводит ООО «ТеплоСервис». \
             Просим заранее запастись водой и не оставлять краны открытыми. \
             Плата за горячую воду за эти дни начислена не будет.\n\n\
             По всем вопросам обращайтесь к диспетчеру по телефону 8 (495) 123-45-67.\n\n\
             С уважением, управляющая компания «Наш Дом».",
            &["вод", "hot water"],
        ),
        (
            "停车场收费通知",
            "各位业主：\n\n根据物业管理委员会的决定，自2027年1月1日起，小区地下停车场的月租费\
             将从每月300元调整为每月350元。已经预付全年费用的业主不受影响，按原价执行至合同到期。\
             新的收费标准适用于所有新签和续签的车位合同。如有疑问，请于工作日9:00至17:00\
             到物业服务中心咨询，电话：021-6688-1234。\n\n阳光花园物业服务中心\n2026年11月20日",
            &["停车", "350"],
        ),
        (
            "RE: RE: Fw: server move",
            "Hi Sergio,\n\nOK, Saturday works for us. We will move the database first and the \
             web servers after, starting at 08:00. Expect about two hours of downtime.\n\n\
             Best,\nTom\n\n--\nTom Becker | Infrastructure | Northwind Ltd\n\
             This e-mail may contain confidential information. If you are not the intended \
             recipient, please delete it.\n\n\
             -----Original Message-----\nFrom: Sergio Kvyato\nSent: Tuesday\nSubject: RE: Fw: server move\n\n\
             > Could we do the move this Saturday instead of next week?\n\
             > > The data centre wants all racks moved by 15 December.\n\
             > > > Forwarding the notice from the data centre below.\n\n\
             Sent from my phone",
            &["saturday", "move", "migration", "downtime"],
        ),
        ("Garden diary", LONG, &["tomato", "tomatoes", "garden"]),
    ];

    /// A long document: past what the model reads.
    #[cfg_attr(not(feature = "builtin-model"), allow(dead_code))] // real-model tests
    const LONG: &str = "Garden diary, 2026 season.\n\n\
        March. The greenhouse was cleaned and the beds dug over. Seeds sown indoors: \
        tomatoes (Sungold, Black Krim, San Marzano), peppers and basil. The early \
        potatoes went in at the end of the month under fleece.\n\n\
        April. Tomato seedlings potted on. Slugs ate half the lettuce; copper tape \
        around the raised beds helped. The apple tree flowered well.\n\n\
        May. Tomatoes planted out in the greenhouse on the 20th, after the last frost. \
        Beans sown directly. Compost bin turned.\n\n\
        June. First strawberries. Watering every evening in the heatwave; the water \
        butts ran dry by the 15th. Blight warning issued for the region.\n\n\
        July. Tomato harvest started: Sungold first, about 2 kg a week. Courgettes \
        everywhere. Blight hit the outdoor potatoes; the haulms were cut down.\n\n\
        August. Best month: about 18 kg of tomatoes in all, most made into sauce \
        and frozen. Beans finished. Apples picked early because of wasps.\n\n\
        September. Greenhouse cleared, garlic planted for next year. Notes for 2027: \
        fewer courgettes, more San Marzano, buy a second water butt, and try \
        blight-resistant potato varieties.\n\n\
        Weather log. March cold and wet; April dry; May mild; June very hot with no \
        rain for three weeks; July warm with storms; August hot; September mild. \
        Rainfall in all about 410 mm, below the usual 520 mm.\n\n\
        Costs. Seeds EUR 46, compost EUR 60, copper tape EUR 12, fleece EUR 15, \
        plot rent EUR 85. In all EUR 218 for the season, against roughly EUR 300 \
        of vegetables at shop prices.\n\n";

    fn tags(t: &[&str]) -> Vec<String> {
        t.iter().map(|s| (*s).to_string()).collect()
    }

    #[test]
    fn the_default_keeps_a_model_already_there() {
        // S36 R5.
        let dir = tempfile::tempdir().unwrap();
        let there = |m: SummaryModel| {
            let f = m.dir(dir.path()).join(m.file().file.name);
            std::fs::create_dir_all(f.parent().unwrap()).unwrap();
            // As long as the real one, taking no room.
            let f = std::fs::File::create(f).unwrap();
            f.set_len(m.file().file.size).unwrap();
        };
        let mut c = blossom_vault::config::ImportConfig::default();
        let used = |c: &_| Summarizer::from_config(c, Some(dir.path())).unwrap();
        assert_eq!(used(&c), Summarizer::Builtin(SummaryModel::Gemma4));
        there(SummaryModel::SmolLm3);
        assert_eq!(used(&c), Summarizer::Builtin(SummaryModel::SmolLm3));
        there(SummaryModel::Gemma4);
        assert_eq!(used(&c), Summarizer::Builtin(SummaryModel::Gemma4));
        c.summary = Some("smollm3".into());
        assert_eq!(used(&c), Summarizer::Builtin(SummaryModel::SmolLm3));
        assert_eq!(SummaryModel::unchosen(None), SummaryModel::Gemma4);
    }

    #[test]
    fn models_and_names() {
        assert_eq!(
            SummaryModel::from_name(" SmolLM3"),
            Some(SummaryModel::SmolLm3)
        );
        assert_eq!(SummaryModel::from_name("off"), None);
        assert_eq!(SummaryModel::SmolLm3.download_mb(), 1915);
        assert_eq!(SummaryModel::Lfm2.download_mb(), 1564);
        assert_eq!(
            SummaryModel::SmolLm3.dir(Path::new("/d")),
            Path::new("/d/models/summary-smollm3-a7bc172")
        );
        for m in SummaryModel::ALL {
            assert_eq!(m.file().file.sha256.len(), 64);
            assert_eq!(m.file().revision.len(), 40);
            assert_eq!(SummaryModel::from_name(m.name()), Some(m));
        }
    }

    #[test]
    fn the_prompt() {
        let user = prompt(
            "Invoice 114",
            &"word ".repeat(5_000),
            &tags(&["finance", "garden"]),
        );
        assert!(user.contains("Prefer tags from this list when they fit: finance, garden."));
        assert!(user.starts_with("<document>\nTitle: Invoice 114\n\nword word"));
        assert!(user.len() < READ_CHARS + 1_500);
        // The end is read too, and Chinese takes fewer characters.
        let long = format!("{}So we chose Tuesday.", "word ".repeat(5_000));
        assert!(prompt("", &long, &[]).contains("[…]\nword"));
        assert!(prompt("", &long, &[]).contains("So we chose Tuesday."));
        let chinese = read(&"会议纪要".repeat(5_000));
        assert!(
            tokens(&chinese) <= READ_TOKENS * 1.05,
            "{}",
            tokens(&chinese)
        );
        assert_eq!(read(" short "), "short");
    }

    #[test]
    fn an_email_names_who_is_asked() {
        let p = prompt(
            "",
            "From: Anna Berg <a@example.com>\nTo: Sergey <s@example.com>\n\nHi",
            &[],
        );
        assert!(p.contains("from Anna Berg to Sergey: "), "{p}");
        for other in [
            "From: Anna\nTo: Tom <t@example.com>, Sergey <s@example.com>\n\nHi",
            "From: a@example.com\n\nHi",
            "From here\nTo: there",
            "",
        ] {
            assert!(!prompt("", other, &[]).contains("This email"), "{other}");
        }
    }

    #[test]
    fn the_language_is_named_when_letters_tell() {
        // S36 R10.
        for (text, name) in [
            (
                "Горячая вода будет отключена, просим вас не открывать краны (OOO)",
                "Russian",
            ),
            ("Гарячої води не буде до середи", "Ukrainian"),
            ("自2027年1月1日起停车场收费", "Chinese"),
            ("駐車場のりょうきんについて", "Japanese"),
            (
                "Die Sitzung ist am Freitag. Да.",
                "the language of the document",
            ),
            ("", "the language of the document"),
        ] {
            let p = prompt("", text, &[]);
            assert!(p.ends_with(&format!("in {name}.")), "{text}: {p}");
        }
    }

    #[test]
    fn points_and_action_items() {
        // S36 R7, R8.
        let s = parse(
            "Summary: Anna sums up the meeting. The team chose Tuesday.\n\nKey points:\n\
             - Budget: €1,200\n* Budget: €1,200\n- Starts 8 January\n\nAction items:\n\
             - [ ] Tom: send the list, by Friday\n\nTags: work",
            &[],
        );
        assert_eq!(s.points, ["Budget: €1,200", "Starts 8 January"]);
        assert_eq!(s.actions, ["Tom: send the list, by Friday"]);
        assert_eq!(
            s.org(),
            "*Summary:* Anna sums up the meeting. The team chose Tuesday.\n\n*Key points*\n\
             - Budget: €1,200\n- Starts 8 January\n\n*Action items*\n\
             - [ ] Tom: send the list, by Friday"
        );
        // Nothing to do, nothing to say: no headings.
        let s = parse(
            "## Summary\nA receipt.\nKey points: None\nAction items:\n- None.\nTags: a",
            &[],
        );
        assert_eq!(s.org(), "*Summary:* A receipt.");
        assert_eq!(s.tags, ["a"]);
    }

    #[test]
    fn reading_answers() {
        // S20 R5: the vault's tags first, then at most two new ones.
        let vault = tags(&["Finance", "garden", "work"]);
        let s = parse(
            "Summary: Invoice from **ACME GmbH** for October hosting, €1,240.00.\n\
             It is due in 14 days.\n\nTags: finance, invoice, #hosting, ACME-GmbH, 2026",
            &vault,
        );
        assert_eq!(
            s.text,
            "Invoice from ACME GmbH for October hosting, €1,240.00. It is due in 14 days."
        );
        assert_eq!(s.tags, ["Finance", "invoice", "hosting"]);
        let s = parse("A letter.\nTags: work, garden", &vault);
        assert_eq!(s.text, "A letter.");
        assert_eq!(s.tags, ["work", "garden"]);
        let s = parse("Rules for plot holders. Tags: garden, rules", &vault);
        assert_eq!(
            (s.text.as_str(), s.tags.len()),
            ("Rules for plot holders.", 2)
        );
        assert_eq!(
            sentences("One. Two. Three. Four. Five. Six.", 5),
            "One. Two. Three. Four. Five."
        );
        assert_eq!(sentences("v1.2 is out", 1), "v1.2 is out");
        assert_eq!(clean_tag(" Contract Renewal "), "contract_renewal");
        assert_eq!(clean_tag("договор"), "договор");
        assert_eq!(clean_tag("a.b!"), "ab");
    }
}
