//! Spelling, grammar and style from `OfflineGloss` (S33): its command line
//! program, or its server.
//!
//! Blossom checks nothing itself. What `OfflineGloss` couldn't check (no
//! dictionary, no model) comes back in words, beside what it found (R7).

use std::io::{BufRead as _, BufReader, Read, Write as _};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use blossom_vault::config::{Secret, WritingConfig, expand};
use serde_json::{Value, json};

/// The program's name on PATH.
pub const PROGRAM: &str = "offlinegloss";

/// What does the checking (R8).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Checker {
    /// The command line program.
    Program(PathBuf),
    /// A server: its address and token.
    Server(String, Option<Secret>),
}

impl Checker {
    /// The choice in `[writing]`: the server when one is given, else the
    /// program chosen, else the one on PATH.
    ///
    /// # Errors
    ///
    /// There is no such program.
    pub fn from_config(c: &WritingConfig) -> Result<Checker, String> {
        let given = |s: &Option<String>| {
            let s = s.as_deref().map(str::trim).filter(|s| !s.is_empty());
            s.map(String::from)
        };
        if let Some(url) = given(&c.server) {
            if !url.starts_with("http://") && !url.starts_with("https://") {
                return Err(format!(
                    "The server's address must start with http:// or https://: {url}"
                ));
            }
            let url = url.trim_end_matches('/').to_string();
            return Ok(Checker::Server(url, c.token.clone()));
        }
        if let Some(p) = given(&c.program) {
            let path = expand(&p);
            return if path.is_file() {
                Ok(Checker::Program(path))
            } else {
                Err(format!("OfflineGloss isn't at {}", path.display()))
            };
        }
        blossom_vault::convert::find(PROGRAM)
            .map(Checker::Program)
            .ok_or_else(|| {
                "OfflineGloss isn't found on this computer; choose it in Settings → Writing".into()
            })
    }
}

/// How a finding is shown (R3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A misspelled or unknown word.
    Spelling,
    /// A sentence with a mistake.
    Grammar,
    /// Anything else, also what Blossom doesn't know (R10).
    Style,
}

/// A place in the text, in characters.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Place {
    /// The first character.
    pub start: usize,
    /// After the last one.
    pub end: usize,
}

/// One thing that could be better.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finding {
    /// `OfflineGloss`'s name for it: `spelling`, `simpler_word`, …
    pub category: String,
    /// Where; none when it is about the whole text.
    pub place: Option<Place>,
    /// Why.
    pub reason: String,
    /// What could stand there instead.
    pub suggestions: Vec<String>,
}

impl Finding {
    /// How it is shown.
    #[must_use]
    pub fn kind(&self) -> Kind {
        match self.category.as_str() {
            "spelling" | "unknown_word" => Kind::Spelling,
            "grammar" => Kind::Grammar,
            _ => Kind::Style,
        }
    }

    /// The category in words.
    #[must_use]
    pub fn label(&self) -> String {
        in_words(&self.category)
    }
}

/// `simpler_word` → `Simpler word`.
fn in_words(name: &str) -> String {
    capital(&name.replace('_', " "))
}

fn capital(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |c| {
        c.to_uppercase().chain(chars).collect::<String>()
    })
}

/// What a check gave.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    /// The findings.
    pub findings: Vec<Finding>,
    /// What wasn't checked, and why, one sentence each (R7).
    pub missing: Vec<String>,
}

/// Which checks to run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    /// Spelling and style: instant, no model.
    Instant,
    /// Grammar, with the language model: up to minutes.
    Grammar,
}

/// Checks `text`, an org section. Findings are handed to `found` as they
/// come and are all in the report too. `cancel` stops it.
///
/// # Errors
///
/// Why nothing could be checked.
pub fn check(
    checker: &Checker,
    text: &str,
    part: Part,
    cancel: &AtomicBool,
    found: &mut dyn FnMut(Vec<Finding>),
) -> Result<Report, String> {
    match checker {
        Checker::Program(program) => {
            let mut args = vec!["write", "check", "--format", "org"];
            if part == Part::Grammar {
                args.extend(["--ai", "--only", "grammar"]);
            }
            let out = run(program, &args, text, cancel)?;
            let answer = out.answer()?;
            let mut report = report(&answer, part);
            // The program's own notes also say what to install.
            let notes: Vec<String> = out
                .stderr
                .lines()
                .filter_map(|l| l.trim().strip_prefix("note: "))
                .map(|n| capital(n.trim()))
                .collect();
            if !notes.is_empty() {
                let known = skipped(&answer).len();
                report.missing.splice(..known, notes);
            }
            found(report.findings.clone());
            Ok(report)
        }
        Checker::Server(url, token) => {
            let mut body = json!({ "text": text, "format": "org" });
            if part == Part::Grammar {
                body["parts"] = json!(["model"]);
                body["only"] = json!(["grammar"]);
                body["stream"] = json!(true);
            }
            let answer = post(
                url,
                token.as_ref(),
                "/v1/write/check",
                &body,
                cancel,
                &mut |v| found(findings(v)),
            )?;
            let report = report(&answer, part);
            if part == Part::Instant {
                found(report.findings.clone());
            }
            Ok(report)
        }
    }
}

/// Other wordings for `place` of `text`, because of `problem`: the place
/// they replace, which may be wider, and up to three of them.
///
/// # Errors
///
/// Why there are none.
pub fn wordings(
    checker: &Checker,
    text: &str,
    place: &Place,
    problem: &str,
    cancel: &AtomicBool,
) -> Result<(Place, Vec<String>), String> {
    let answer = match checker {
        Checker::Program(program) => {
            let quote: String = text
                .chars()
                .skip(place.start)
                .take(place.end - place.start)
                .collect();
            // `=` so that words starting with a dash aren't options.
            let (quote, problem) = (format!("--quote={quote}"), format!("--problem={problem}"));
            let args = ["write", "wordings", "--format", "org", &quote, &problem];
            run(program, &args, text, cancel)?.answer()?
        }
        Checker::Server(url, token) => {
            let body = json!({
                "text": text, "format": "org", "problem": problem,
                "start": place.start, "end": place.end,
            });
            let path = "/v1/write/wordings";
            post(url, token.as_ref(), path, &body, cancel, &mut |_| {})?
        }
    };
    if let Some(e) = model_error(&answer) {
        return Err(e);
    }
    let place = read_place(&answer["place"]).ok_or("OfflineGloss's answer can't be read")?;
    Ok((place, strings(&answer["suggestions"])))
}

/// Adds `word` to the user's own words in `OfflineGloss` (R5).
///
/// # Errors
///
/// Why it couldn't; always with a server, which can't.
pub fn add_word(checker: &Checker, word: &str) -> Result<(), String> {
    let Checker::Program(program) = checker else {
        return Err("a server can't add words".into());
    };
    let args = ["write", "words", "add", "--", word];
    let out = run(program, &args, "", &AtomicBool::new(false))?;
    if out.ok { Ok(()) } else { Err(out.problem()) }
}

/// What is ready for checking, for Settings (R6): each line, and whether
/// it is good.
#[must_use]
pub fn ready(checker: &Checker) -> Vec<(bool, String)> {
    let never = AtomicBool::new(false);
    match checker {
        Checker::Program(program) => {
            let ask = |args: &[&str]| run(program, args, "", &never).and_then(|o| o.answer());
            let version = match run(program, &["--version"], "", &never) {
                Ok(o) if o.ok => o.stdout.trim().to_string(),
                Ok(o) => return vec![(false, o.problem())],
                Err(e) => return vec![(false, e)],
            };
            let mut out = vec![(true, format!("{version}, {}", program.display()))];
            out.push(match ask(&["dict", "list"]) {
                Ok(v) => dictionaries(&v["dictionaries"]),
                Err(e) => (false, format!("Dictionaries: {e}")),
            });
            out.push(match ask(&["model", "list"]) {
                // `[…]`, or in an object like the dictionaries.
                Ok(v) => models(if v.is_array() { &v } else { &v["models"] }),
                Err(e) => (false, format!("Language models: {e}")),
            });
            out
        }
        Checker::Server(url, token) => match get(url, token.as_ref(), "/v1/info") {
            Ok(v) => {
                let version = v["server_version"].as_str().unwrap_or("?");
                vec![
                    (true, format!("Server {version}, {url}")),
                    dictionaries(&v["dictionaries"]),
                    models(&v["models"]),
                ]
            }
            Err(e) => vec![(false, e)],
        },
    }
}

fn names(list: &Value) -> Vec<String> {
    let items = list.as_array().map_or(&[][..], Vec::as_slice);
    items
        .iter()
        .filter_map(|d| d["name"].as_str().or_else(|| d["id"].as_str()))
        .map(String::from)
        .collect()
}

fn dictionaries(list: &Value) -> (bool, String) {
    let names = names(list);
    if names.is_empty() {
        let how = "`offlinegloss dict install wikt-en-en` adds the English one for spelling";
        (false, format!("No dictionary: {how}"))
    } else {
        (true, format!("Dictionaries: {}", names.join(", ")))
    }
}

fn models(list: &Value) -> (bool, String) {
    let names = names(list);
    if names.is_empty() {
        let how = "grammar needs one; `offlinegloss model catalog` lists them";
        (false, format!("No language model: {how}"))
    } else {
        (true, format!("Language models: {}", names.join(", ")))
    }
}

/// What the program said.
struct Output {
    ok: bool,
    stdout: String,
    stderr: String,
}

impl Output {
    /// The JSON it printed. A check that ran in part has one too, whatever
    /// the exit code.
    fn answer(&self) -> Result<Value, String> {
        let answer: Value = serde_json::from_str(&self.stdout).map_err(|_| self.problem())?;
        // Failed altogether, said in JSON or beside it.
        if let Some(said) = answer["error"]["message"].as_str() {
            return Err(said.to_string());
        }
        if !self.ok && answer.get("findings").is_none() {
            return Err(self.problem());
        }
        Ok(answer)
    }

    /// Why it failed, in its own words.
    fn problem(&self) -> String {
        // Options this version doesn't have.
        if self.stderr.contains("unexpected argument")
            || self.stderr.contains("unrecognized subcommand")
        {
            return "this OfflineGloss is too old for Blossom; update it".into();
        }
        self.stderr
            .lines()
            .map(str::trim)
            .find(|l| !l.is_empty() && !l.starts_with("note:"))
            .map_or_else(
                || "OfflineGloss gave no answer".into(),
                |l| l.trim_start_matches("error: ").to_string(),
            )
    }
}

/// The most output read, far more than any answer.
const LIMIT: u64 = 64 * 1024 * 1024;

/// Runs the program with `input` on its standard input until it ends or
/// `cancel` is set.
fn run(
    program: &PathBuf,
    args: &[&str],
    input: &str,
    cancel: &AtomicBool,
) -> Result<Output, String> {
    let mut child = Command::new(program)
        .args(["--json", "--no-history", "--color", "never"])
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("{} doesn't start: {e}", program.display()))?;
    // Pipes on threads of their own, so that a full one can't stall it.
    if let Some(mut stdin) = child.stdin.take() {
        let input = input.to_string();
        std::thread::spawn(move || {
            let _ = stdin.write_all(input.as_bytes());
        });
    }
    let read = |pipe: Option<Box<dyn Read + Send>>| {
        std::thread::spawn(move || {
            let mut out = Vec::new();
            if let Some(p) = pipe {
                let _ = p.take(LIMIT).read_to_end(&mut out);
            }
            String::from_utf8_lossy(&out).into_owned()
        })
    };
    let stdout = read(child.stdout.take().map(|p| Box::new(p) as _));
    let stderr = read(child.stderr.take().map(|p| Box::new(p) as _));
    let status = loop {
        if cancel.load(Ordering::Relaxed) {
            let _ = child.kill();
            let _ = child.wait();
            return Err("stopped".into());
        }
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => std::thread::sleep(Duration::from_millis(20)),
            Err(e) => return Err(e.to_string()),
        }
    };
    Ok(Output {
        ok: status.success(),
        stdout: stdout.join().unwrap_or_default(),
        stderr: stderr.join().unwrap_or_default(),
    })
}

/// A request to the server, and only to it: redirects aren't followed (R9).
fn agent() -> ureq::Agent {
    let config = ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(10)))
        // A long text's grammar takes many minutes.
        .timeout_global(Some(Duration::from_secs(3600)))
        .max_redirects(0)
        .http_status_as_error(false)
        .build();
    ureq::Agent::new_with_config(config)
}

fn bearer(token: Option<&Secret>) -> String {
    format!("Bearer {}", token.map_or("", |t| t.0.trim()))
}

/// What went wrong, in the server's words when it has some.
fn refused(status: u16, body: &str) -> String {
    if status == 401 {
        return "the server doesn't accept the token; see Settings → Writing".into();
    }
    let said = serde_json::from_str::<Value>(body)
        .ok()
        .and_then(|v| Some(v["error"]["message"].as_str()?.to_string()));
    said.unwrap_or_else(|| format!("the server answered {status}"))
}

fn get(url: &str, token: Option<&Secret>, path: &str) -> Result<Value, String> {
    let mut answer = agent()
        .get(format!("{url}{path}"))
        .header("Authorization", &bearer(token))
        .call()
        .map_err(|e| format!("{url}: {e}"))?;
    let status = answer.status().as_u16();
    let body = answer.body_mut().read_to_string();
    let body = body.map_err(|e| format!("{url}: {e}"))?;
    if status != 200 {
        return Err(refused(status, &body));
    }
    serde_json::from_str(&body).map_err(|_| format!("{url} isn't an OfflineGloss server"))
}

/// Posts `body`; the answer, which in an event stream comes last. Each
/// `findings` event before it goes to `found`.
fn post(
    url: &str,
    token: Option<&Secret>,
    path: &str,
    body: &Value,
    cancel: &AtomicBool,
    found: &mut dyn FnMut(&Value),
) -> Result<Value, String> {
    let mut answer = agent()
        .post(format!("{url}{path}"))
        .header("Authorization", &bearer(token))
        .header("Content-Type", "application/json")
        .send(body.to_string())
        .map_err(|e| format!("{url}: {e}"))?;
    let status = answer.status().as_u16();
    let kind = answer.headers().get("content-type");
    let streams = kind
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.starts_with("text/event-stream"));
    let reader = answer.body_mut().with_config().limit(LIMIT).reader();
    if status != 200 || !streams {
        let mut text = String::new();
        BufReader::new(reader)
            .read_to_string(&mut text)
            .map_err(|e| format!("{url}: {e}"))?;
        if status != 200 {
            return Err(refused(status, &text));
        }
        return serde_json::from_str(&text)
            .map_err(|_| format!("{url} isn't an OfflineGloss server"));
    }
    let mut event = String::new();
    for line in BufReader::new(reader).lines() {
        // Leaving closes the connection, which stops the server's work.
        if cancel.load(Ordering::Relaxed) {
            return Err("stopped".into());
        }
        let line = line.map_err(|e| format!("{url}: {e}"))?;
        if let Some(name) = line.strip_prefix("event:") {
            event = name.trim().to_string();
        } else if let Some(data) = line.strip_prefix("data:") {
            let Ok(data) = serde_json::from_str::<Value>(data.trim()) else {
                continue;
            };
            match event.as_str() {
                "findings" => found(&data),
                "done" => return Ok(data),
                "error" => {
                    let said = data["message"].as_str().unwrap_or("the check failed");
                    return Err(said.to_string());
                }
                _ => {}
            }
        }
    }
    Err("the server stopped before the end".into())
}

fn strings(list: &Value) -> Vec<String> {
    let items = list.as_array().map_or(&[][..], Vec::as_slice);
    items
        .iter()
        .filter_map(|s| s.as_str().map(String::from))
        .collect()
}

fn read_place(v: &Value) -> Option<Place> {
    let at = |key: &str| usize::try_from(v[key].as_u64()?).ok();
    let (start, end) = (at("start")?, at("end")?);
    (start < end).then_some(Place { start, end })
}

/// The findings in an answer; one with several places is several.
fn findings(answer: &Value) -> Vec<Finding> {
    let mut out = Vec::new();
    for f in answer["findings"].as_array().map_or(&[][..], Vec::as_slice) {
        let one = Finding {
            category: f["category"].as_str().unwrap_or("other").to_string(),
            place: None,
            reason: f["reason"].as_str().unwrap_or_default().to_string(),
            suggestions: strings(&f["suggestions"]),
        };
        let places = f["places"].as_array().map_or(&[][..], Vec::as_slice);
        if places.is_empty() {
            out.push(one);
            continue;
        }
        out.extend(places.iter().filter_map(read_place).map(|p| Finding {
            place: Some(p),
            ..one.clone()
        }));
    }
    out
}

/// Checks that had no dictionary or the like.
fn skipped(answer: &Value) -> Vec<String> {
    let list = answer["summary"]["skipped"].as_array();
    list.map_or(&[][..], Vec::as_slice)
        .iter()
        .filter_map(|s| {
            let check = in_words(s["check"].as_str()?);
            Some(format!("{check} not checked: {}", s["reason"].as_str()?))
        })
        .collect()
}

/// Why the model's part failed.
fn model_error(answer: &Value) -> Option<String> {
    let said = answer["model"]["error"]["message"].as_str()?;
    Some(said.to_string())
}

fn report(answer: &Value, part: Part) -> Report {
    let mut missing = skipped(answer);
    if let Some(e) = model_error(answer) {
        missing.push(format!("Grammar not checked: {e}"));
    }
    let summary = &answer["summary"];
    let not_run = summary["not_run"].as_array().map_or(&[][..], Vec::as_slice);
    let because = |reason: &str| -> Vec<String> {
        let these = not_run.iter().filter(|n| n["reason"] == reason);
        these
            .filter_map(|n| Some(n["check"].as_str()?.replace('_', " ")))
            .collect()
    };
    let language = because("language");
    if !language.is_empty() {
        missing.push(format!(
            "Not checked in this language: {}",
            language.join(", ")
        ));
    } else if summary["lang"].is_string() && missing.is_empty() && part == Part::Instant {
        // Versions before its spec 012 only read paragraphs then.
        missing.push("Most checks are for English texts only".into());
    }
    if !because("unreadable").is_empty() {
        missing.push("Part of the model's answer couldn't be read".into());
    }
    let left = answer["not_read"]
        .as_array()
        .or_else(|| summary["not_read"].as_array())
        .map_or(0, Vec::len);
    if left > 0 {
        missing.push(format!("The model couldn't read {left} parts of the text"));
    }
    Report {
        findings: findings(answer),
        missing,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    fn quiet() -> AtomicBool {
        AtomicBool::new(false)
    }

    /// A stand-in for `offlinegloss`: a script that keeps its arguments
    /// and input and runs `body`.
    #[cfg(unix)]
    fn program(dir: &std::path::Path, body: &str) -> Checker {
        let path = dir.join("offlinegloss");
        let here = dir.display();
        let script = format!(
            "#!/bin/sh\nprintf '%s\\n' \"$@\" > '{here}/args'\ncat > '{here}/input'\n{body}\n"
        );
        // Written by another process: a file this one has open for writing is
        // still open in what a test beside it is starting, and can't be run.
        let written = Command::new("sh")
            .args(["-c", r#"printf %s "$2" > "$1" && chmod +x "$1""#, "sh"])
            .arg(&path)
            .arg(script)
            .status()
            .unwrap();
        assert!(written.success());
        Checker::Program(path)
    }

    /// Answers one request with `answer`; what was asked.
    fn server(answer: &'static str) -> (String, std::thread::JoinHandle<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let asked = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut asked = Vec::new();
            let mut part = [0; 4096];
            loop {
                let n = stream.read(&mut part).unwrap();
                asked.extend_from_slice(&part[..n]);
                let text = String::from_utf8_lossy(&asked).into_owned();
                let Some((head, body)) = text.split_once("\r\n\r\n") else {
                    continue;
                };
                let long = head
                    .lines()
                    .find_map(|l| {
                        l.to_lowercase()
                            .strip_prefix("content-length:")
                            .map(str::to_string)
                    })
                    .map_or(0, |l| l.trim().parse::<usize>().unwrap());
                if body.len() >= long || n == 0 {
                    stream.write_all(answer.as_bytes()).unwrap();
                    return text;
                }
            }
        });
        (url, asked)
    }

    const INSTANT: &str = r#"{"summary":{"skipped":[{"check":"spelling","reason":"no English–English dictionary"}]},
        "findings":[{"category":"simpler_word","places":[{"start":2,"end":9,"quote":"utilize"}],
        "reason":"A shorter word reads faster.","suggestions":["use"]},
        {"category":"brand_new","places":[],"reason":"Hm.","suggestions":[]}],"model":null}"#;

    #[test]
    #[cfg(unix)]
    fn the_program_checks_and_says_what_is_missing() {
        // S33 R1, R7, R8, R10.
        let dir = tempfile::tempdir().unwrap();
        let checker = program(
            dir.path(),
            &format!(
                "echo 'note: spelling not checked: no dictionary (install it with `x`)' >&2\n\
                 cat <<'END'\n{INSTANT}\nEND"
            ),
        );
        let mut seen = 0;
        let r = check(
            &checker,
            "* ü utilize",
            Part::Instant,
            &quiet(),
            &mut |f| {
                seen += f.len();
            },
        )
        .unwrap();
        assert_eq!(seen, 2);
        assert_eq!(r.findings[0].place, Some(Place { start: 2, end: 9 }));
        assert_eq!(r.findings[0].suggestions, ["use"]);
        assert_eq!(r.findings[0].label(), "Simpler word");
        assert_eq!(
            (r.findings[1].kind(), &r.findings[1].place),
            (Kind::Style, &None)
        );
        assert_eq!(
            r.missing,
            ["Spelling not checked: no dictionary (install it with `x`)"]
        );
        let read = |name| std::fs::read_to_string(dir.path().join(name)).unwrap();
        assert_eq!(read("input"), "* ü utilize");
        assert!(read("args").contains("--no-history"));
        assert!(!read("args").contains("--ai"));
    }

    #[test]
    #[cfg(unix)]
    fn grammar_without_a_model_is_named() {
        // S33 R2, R7: the exit code isn't 0, but there is an answer.
        let dir = tempfile::tempdir().unwrap();
        let checker = program(
            dir.path(),
            r#"echo '{"summary":{"skipped":[]},"findings":[],"model":{"error":{"code":"model_needed","message":"needs a language model"}}}'; exit 6"#,
        );
        let r = check(&checker, "x", Part::Grammar, &quiet(), &mut |_| {}).unwrap();
        assert_eq!(r.missing, ["Grammar not checked: needs a language model"]);
        let args = std::fs::read_to_string(dir.path().join("args")).unwrap();
        assert!(args.contains("--ai\n--only\ngrammar\n"), "{args}");
        let place = Place { start: 0, end: 1 };
        let checker = program(
            dir.path(),
            r#"echo '{"error":{"code":"model_needed","message":"no model"}}'; exit 6"#,
        );
        let e = wordings(&checker, "x", &place, "", &quiet()).unwrap_err();
        assert_eq!(e, "no model");
        let checker = program(
            dir.path(),
            r#"echo '{"suggestions":[]}'; echo 'error: no model' >&2; exit 6"#,
        );
        let e = wordings(&checker, "x", &place, "", &quiet()).unwrap_err();
        assert_eq!(e, "no model");
        // No answer at all: its own words.
        let checker = program(dir.path(), "echo 'error: broken data' >&2; exit 4");
        let e = check(&checker, "x", Part::Instant, &quiet(), &mut |_| {}).unwrap_err();
        assert_eq!(e, "broken data");
        let checker = program(
            dir.path(),
            "echo \"error: unexpected argument '--only' found\" >&2; exit 2",
        );
        let e = check(&checker, "x", Part::Grammar, &quiet(), &mut |_| {}).unwrap_err();
        assert!(e.contains("too old"), "{e}");
    }

    #[test]
    #[cfg(unix)]
    fn a_long_check_can_be_stopped() {
        // S33 R2.
        let dir = tempfile::tempdir().unwrap();
        let checker = program(dir.path(), "exec sleep 60");
        let cancel = quiet();
        let start = std::time::Instant::now();
        std::thread::scope(|s| {
            s.spawn(|| {
                std::thread::sleep(Duration::from_millis(100));
                cancel.store(true, Ordering::Relaxed);
            });
            let r = check(&checker, "x", Part::Grammar, &cancel, &mut |_| {});
            assert_eq!(r, Err("stopped".into()));
        });
        assert!(start.elapsed() < Duration::from_secs(20));
    }

    #[test]
    #[cfg(unix)]
    fn words_and_wordings_of_the_program() {
        // S33 R5.
        let dir = tempfile::tempdir().unwrap();
        let checker = program(
            dir.path(),
            r#"echo '{"place":{"start":0,"end":9,"quote":"-x is it."},"suggestions":["It is."]}'"#,
        );
        let place = Place { start: 0, end: 2 };
        let w = wordings(&checker, "-x is it.", &place, "odd", &quiet()).unwrap();
        assert_eq!(w, (Place { start: 0, end: 9 }, vec!["It is.".to_string()]));
        let args = || std::fs::read_to_string(dir.path().join("args")).unwrap();
        assert!(args().contains("--quote=-x\n--problem=odd\n"), "{}", args());
        add_word(&checker, "--Blossom").unwrap();
        assert!(
            args().ends_with("words\nadd\n--\n--Blossom\n"),
            "{}",
            args()
        );
        let server = Checker::Server("http://127.0.0.1:1".into(), None);
        assert!(add_word(&server, "x").is_err());
    }

    #[test]
    fn a_server_streams_its_findings() {
        // S33 R8, R9.
        let (url, asked) = server(
            "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\nconnection: close\r\n\r\n\
             event: status\ndata: {\"state\":\"loading\"}\n\n\
             event: findings\ndata: {\"check\":\"grammar\",\"findings\":[{\"category\":\"grammar\",\
             \"places\":[{\"start\":0,\"end\":3}],\"reason\":\"r\",\"suggestions\":[\"He is\"]}]}\n\n\
             event: done\ndata: {\"summary\":{\"not_run\":[{\"check\":\"tone\",\"reason\":\"language\"}]},\
             \"findings\":[{\"category\":\"grammar\",\"places\":[{\"start\":0,\"end\":3}],\
             \"reason\":\"r\",\"suggestions\":[\"He is\"]}],\"model\":{\"error\":null}}\n\n",
        );
        let token = Some(Secret("s3cret".into()));
        let checker = Checker::Server(url, token);
        let mut seen = Vec::new();
        let r = check(&checker, "He are", Part::Grammar, &quiet(), &mut |f| {
            seen.extend(f);
        })
        .unwrap();
        assert_eq!(seen, r.findings);
        assert_eq!(seen[0].kind(), Kind::Grammar);
        assert_eq!(r.missing, ["Not checked in this language: tone"]);
        let asked = asked.join().unwrap();
        assert!(asked.starts_with("POST /v1/write/check "), "{asked}");
        assert!(asked.contains("Bearer s3cret"));
        assert!(asked.contains("\"parts\":[\"model\"]") && asked.contains("\"format\":\"org\""));
        assert!(!format!("{checker:?}").contains("s3cret"));
    }

    #[test]
    fn a_server_refuses() {
        let (url, _asked) =
            server("HTTP/1.1 401 Unauthorized\r\ncontent-length: 2\r\nconnection: close\r\n\r\n{}");
        let checker = Checker::Server(url, None);
        let lines = ready(&checker);
        assert!(!lines[0].0 && lines[0].1.contains("token"), "{lines:?}");
        // A redirect isn't followed: the text stays with this server.
        let (url, _asked) = server(
            "HTTP/1.1 307 Temporary Redirect\r\nlocation: http://127.0.0.1:1/\r\n\
             content-length: 0\r\nconnection: close\r\n\r\n",
        );
        let checker = Checker::Server(url, None);
        let e = check(&checker, "x", Part::Instant, &quiet(), &mut |_| {}).unwrap_err();
        assert!(e.contains("307"), "{e}");
    }

    /// Against the real `OfflineGloss` in `BLOSSOM_OFFLINEGLOSS`: the
    /// program's path, or a server's address and, after a space, token.
    #[test]
    #[ignore = "needs OfflineGloss"]
    fn the_real_one() {
        let given = std::env::var("BLOSSOM_OFFLINEGLOSS").unwrap();
        let (first, token) = given.split_once(' ').unwrap_or((&given, ""));
        let server = first.starts_with("http");
        let checker = Checker::from_config(&WritingConfig {
            program: (!server).then(|| first.to_string()),
            server: server.then(|| first.to_string()),
            token: Some(Secret(token.into())),
        })
        .unwrap();
        println!("{:#?}", ready(&checker));
        let text =
            "* Ünüsual\nWe utilize it 你好 in order to win.\n#+begin_src sh\nutilize\n#+end_src\n";
        for part in [Part::Instant, Part::Grammar] {
            println!("{:#?}", check(&checker, text, part, &quiet(), &mut |_| {}));
        }
        let r = check(&checker, text, Part::Instant, &quiet(), &mut |_| {}).unwrap();
        let words: Vec<String> = r
            .findings
            .iter()
            .filter_map(|f| f.place.as_ref())
            .map(|p| text.chars().skip(p.start).take(p.end - p.start).collect())
            .collect();
        assert_eq!(words, ["utilize", "in order to"]);
        let place = r.findings[0].place.clone().unwrap();
        println!("{:?}", wordings(&checker, text, &place, "long", &quiet()));
        println!("{:?}", add_word(&checker, "Blossom"));
    }

    #[test]
    fn the_choice_in_the_settings() {
        // S33 R6.
        let c = |program: &str, server: &str| {
            Checker::from_config(&WritingConfig {
                program: Some(program.into()),
                server: Some(server.into()),
                token: None,
            })
        };
        assert_eq!(
            c("/x", " http://h:7737/ "),
            Ok(Checker::Server("http://h:7737".into(), None))
        );
        assert!(c("", "h:7737").unwrap_err().contains("http://"));
        assert!(c("/nowhere/x", "").unwrap_err().contains("/nowhere/x"));
    }
}
