//! Summaries and tags for imported files (S20 R5, R6, R15): which model,
//! the prompt, and reading its answer. Running a built-in model needs the
//! `builtin-model` feature (`summarise.rs`); this part is always there so
//! settings can be shown without it.

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::{Value, json};

use crate::model::ModelFile;
use crate::{SemanticError, ServerSettings};

/// A built-in summary model, a GGUF file (`Q4_K_M`) and its tokenizer.
/// Chosen by the summary bake-off (S20 design): stable summaries first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SummaryModel {
    /// SmolLM3-3B, the default: ~1.9 GB, writes in the document's
    /// language, Apache-2.0.
    SmolLm3,
    /// LFM2-2.6B: ~1.6 GB, the most detailed in English, LFM Open License.
    Lfm2,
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
    pub const ALL: [SummaryModel; 2] = [SummaryModel::SmolLm3, SummaryModel::Lfm2];

    /// The config name.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            SummaryModel::SmolLm3 => "smollm3",
            SummaryModel::Lfm2 => "lfm2",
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
        }
    }

    /// What it is good at, shown in Settings after its name.
    #[must_use]
    pub fn about(self) -> &'static str {
        match self {
            SummaryModel::SmolLm3 => "steady summaries in the document's own language",
            SummaryModel::Lfm2 => "the most detailed summaries, in English",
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
        }
    }

    /// The weights (first) and the tokenizer, pinned.
    #[must_use]
    pub fn files(self) -> [SummaryFile; 2] {
        match self {
            SummaryModel::SmolLm3 => [
                SummaryFile {
                    repo: "unsloth/SmolLM3-3B-GGUF",
                    revision: "a7bc17204c8a326d6bd6e466e076959eddae2025",
                    file: ModelFile {
                        name: "SmolLM3-3B-Q4_K_M.gguf",
                        size: 1_915_306_528,
                        sha256: "4de907d2d388a5508fb7cb443a06effe14cce3518b0a78d3bdd9e74d9edce989",
                    },
                },
                SummaryFile {
                    repo: "HuggingFaceTB/SmolLM3-3B",
                    revision: "a07cc9a04f16550a088caea529712d1d335b0ac1",
                    file: ModelFile {
                        name: "tokenizer.json",
                        size: 17_208_819,
                        sha256: "7b6a500b662a34eb3f0374db856ba4ad7de4c81040571d78dc0d357238930005",
                    },
                },
            ],
            SummaryModel::Lfm2 => [
                SummaryFile {
                    repo: "LiquidAI/LFM2-2.6B-GGUF",
                    revision: "a759abdc5955d4ca97763e5cb7ff3940589ba898",
                    file: ModelFile {
                        name: "LFM2-2.6B-Q4_K_M.gguf",
                        size: 1_563_668_704,
                        sha256: "384bc877b6c37064982f96885bef69e4475919f5969218ed4e3b9399ae0340df",
                    },
                },
                SummaryFile {
                    repo: "LiquidAI/LFM2-2.6B",
                    revision: "36ed799f7024ef169ba92ffe184821835e15cc66",
                    file: ModelFile {
                        name: "tokenizer.json",
                        size: 4_732_406,
                        sha256: "89f0c8a6a1a96dd707d2efd06d815aa86123aaaad8328dda13188fcad6e25592",
                    },
                },
            ],
        }
    }

    /// Where its files live under the data folder.
    #[must_use]
    pub fn dir(self, data_dir: &Path) -> PathBuf {
        let [weights, _] = self.files();
        data_dir.join("models").join(format!(
            "summary-{}-{}",
            self.name(),
            &weights.revision[..7]
        ))
    }

    /// Total download size in bytes.
    #[must_use]
    pub fn download_size(self) -> u64 {
        self.files().iter().map(|f| f.file.size).sum()
    }

    /// Download size in MB, rounded.
    #[must_use]
    pub fn download_mb(self) -> u64 {
        (self.download_size() + 500_000) / 1_000_000
    }

    /// Whether every file is present with its pinned size.
    #[must_use]
    pub fn is_downloaded(self, data_dir: &Path) -> bool {
        let dir = self.dir(data_dir);
        self.files().iter().all(|f| {
            std::fs::metadata(dir.join(f.file.name))
                .is_ok_and(|m| m.is_file() && m.len() == f.file.size)
        })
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
    /// The choice in `[import]`: `summary = "smollm3"` (the default),
    /// `lfm2`, `server` (with `server`, `server_model`,
    /// `api_key_env`) or `off`.
    ///
    /// # Errors
    ///
    /// For an unknown name, or an `api_key_env` that isn't set.
    pub fn from_config(c: &blossom_vault::config::ImportConfig) -> Result<Summarizer, String> {
        let name = c.summary.as_deref().unwrap_or("smollm3").trim();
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
            "[import] summary: unknown \"{name}\" (smollm3, lfm2, server or off)"
        ))
    }
}

/// A summary and its tags.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Summary {
    /// A few sentences.
    pub text: String,
    /// Three to five tags, the vault's own first (S20 R5).
    pub tags: Vec<String>,
}

/// How much of the document the model reads, in characters (about 2,000
/// tokens).
pub const READ_CHARS: usize = 8_000;

/// At most this many of the vault's tags are offered to the model.
const OFFERED_TAGS: usize = 60;

/// The system and user messages asking for a summary of `text`, titled
/// `title`, with the vault's `tags` (most used first) to choose from. The
/// document comes first and the instructions after it, which small models
/// follow better.
#[must_use]
pub fn prompt(title: &str, text: &str, tags: &[String]) -> (String, String) {
    prompt_reading(title, text, tags, READ_CHARS)
}

/// [`prompt`], reading at most `chars` characters of `text`.
#[must_use]
pub fn prompt_reading(title: &str, text: &str, tags: &[String], chars: usize) -> (String, String) {
    let system = "You summarise documents for a personal notes app. You answer briefly \
                  and only in the form asked for."
        .to_string();
    let mut user = String::from("<document>\n");
    if !title.trim().is_empty() {
        user.push_str("Title: ");
        user.push_str(title.trim());
        user.push_str("\n\n");
    }
    user.push_str(head(text, chars));
    user.push_str(
        "\n</document>\n\nWrite a summary of the document above in 2 to 4 sentences of \
         your own words, in the language of the document: what it is, who it is from or \
         about, and the key facts (amounts, dates, decisions). Do not copy the document. \
         Then give 3 to 5 tags: single lowercase words.",
    );
    if !tags.is_empty() {
        let offered: Vec<&str> = tags.iter().take(OFFERED_TAGS).map(String::as_str).collect();
        user.push_str(" Prefer tags from this list when they fit: ");
        user.push_str(&offered.join(", "));
        user.push('.');
    }
    user.push_str(
        "\n\nAnswer in exactly this form:\nSummary: <sentences>\nTags: <tag>, <tag>, <tag>",
    );
    (system, user)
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

/// Reads a model's answer: the summary and tags, the vault's `tags`
/// first (spelled as in the vault), then at most two new ones, five in
/// all (S20 R5).
#[must_use]
pub fn parse(answer: &str, tags: &[String]) -> Summary {
    // A model may think aloud first.
    let answer = match answer.rfind("</think>") {
        Some(at) => &answer[at + "</think>".len()..],
        None => answer,
    };
    let mut answer = answer.replace("**", "");
    // "Tags:" at the end of the summary's line starts a line of its own.
    for label in ["Tags:", "tags:", "TAGS:"] {
        answer = answer.replace(&format!(" {label}"), &format!("\n{label}"));
    }
    let mut text = String::new();
    let mut proposed = Vec::new();
    for line in answer.lines() {
        let line = line.trim();
        let lower = line.to_lowercase();
        if lower.starts_with("tags:") || lower.starts_with("tags :") {
            let rest = &line[line.find(':').map_or(0, |i| i + 1)..];
            proposed.extend(
                rest.split([',', ';', ' '])
                    .map(clean_tag)
                    .filter(|t| !t.is_empty()),
            );
            continue;
        }
        let line = if lower.starts_with("summary:") {
            line["summary:".len()..].trim()
        } else {
            line
        };
        if !line.is_empty() {
            if !text.is_empty() {
                text.push(' ');
            }
            text.push_str(line);
        }
    }
    Summary {
        text: sentences(&text, 5),
        tags: choose_tags(&proposed, tags),
    }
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

/// Asks an OpenAI-compatible server for a summary (`POST
/// {url}/chat/completions`).
///
/// # Errors
///
/// When the server can't be reached or answers with an error.
pub fn summarise_with_server(
    settings: &ServerSettings,
    title: &str,
    text: &str,
    tags: &[String],
) -> Result<Summary, SemanticError> {
    let base = settings.url.trim().trim_end_matches('/');
    let endpoint = if base.ends_with("/chat/completions") {
        base.to_string()
    } else {
        format!("{base}/chat/completions")
    };
    let fail = |what: String| SemanticError::Embed(format!("{endpoint}: {what}"));
    let config = ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_global(Some(Duration::from_secs(300)))
        .http_status_as_error(false)
        .build();
    let agent = ureq::Agent::new_with_config(config);
    let (system, user) = prompt(title, text, tags);
    let body = json!({
        "model": settings.model,
        "messages": [
            { "role": "system", "content": system },
            { "role": "user", "content": user },
        ],
        "temperature": 0.2,
        "max_tokens": 400,
    });
    let mut req = agent
        .post(&endpoint)
        .header("Content-Type", "application/json");
    if let Some(key) = &settings.api_key {
        req = req.header("Authorization", &format!("Bearer {key}"));
    }
    let mut resp = req.send_json(&body).map_err(|e| fail(e.to_string()))?;
    let status = resp.status();
    let answer = resp
        .body_mut()
        .read_to_string()
        .map_err(|e| fail(e.to_string()))?;
    if !status.is_success() {
        return Err(fail(format!(
            "{status}: {}",
            answer.chars().take(300).collect::<String>()
        )));
    }
    let value: Value = serde_json::from_str(&answer).map_err(|e| fail(e.to_string()))?;
    let content = value
        .pointer("/choices/0/message/content")
        .and_then(Value::as_str)
        .ok_or_else(|| fail("unexpected answer".into()))?;
    Ok(parse(content, tags))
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
    fn models_and_names() {
        assert_eq!(
            SummaryModel::from_name(" SmolLM3"),
            Some(SummaryModel::SmolLm3)
        );
        assert_eq!(SummaryModel::from_name("off"), None);
        assert_eq!(SummaryModel::SmolLm3.download_mb(), 1933);
        assert_eq!(SummaryModel::Lfm2.download_mb(), 1568);
        assert_eq!(
            SummaryModel::SmolLm3.dir(Path::new("/d")),
            Path::new("/d/models/summary-smollm3-a7bc172")
        );
        for m in SummaryModel::ALL {
            for f in m.files() {
                assert_eq!(f.file.sha256.len(), 64);
                assert_eq!(f.revision.len(), 40);
            }
        }
    }

    #[test]
    fn the_prompt() {
        let (_, user) = prompt(
            "Invoice 114",
            &"word ".repeat(5_000),
            &tags(&["finance", "garden"]),
        );
        assert!(user.contains("Prefer tags from this list when they fit: finance, garden."));
        assert!(user.starts_with("<document>\nTitle: Invoice 114\n\nword word"));
        assert!(user.len() < READ_CHARS + 1_000);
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
        let s = parse(
            "<think>\nhmm\n</think>\nA letter.\nTags: work, garden",
            &vault,
        );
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
