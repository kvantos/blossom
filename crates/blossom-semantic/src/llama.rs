//! The built-in language models, run by llama.cpp's `llama-server`, a
//! program of its own that comes with Blossom (S36 R1, R2).

use std::hash::{BuildHasher, Hasher, RandomState};
use std::io::{BufRead, BufReader};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::chat::{Chat, Request, ask};
use crate::{Graphics, SemanticError, ServerSettings, SummaryModel};

/// Prompt and answer together, in tokens.
const CONTEXT: usize = 4096;

/// How long loading a model may take (a slow disk, 3 GB).
const LOAD: Duration = Duration::from_mins(3);

/// Runs the server (`$@`) and stops it when Blossom's end of the pipe on
/// standard input closes, which it does however Blossom ends.
const KEEPER: &str = r#"exec 3<&0
"$@" 3<&- </dev/null >/dev/null &
p=$!
{ cat <&3; kill "$p"; sleep 5; kill -9 "$p"; } >/dev/null 2>&1 &
w=$!
exec 3<&-
wait "$p"
kill "$w""#;

/// A built-in model, loaded and ready to answer; unloaded when dropped.
#[derive(Debug)]
pub struct LocalModel {
    model: SummaryModel,
    graphics: Graphics,
    keeper: Child,
    /// Closing it ends the server.
    pipe: Option<ChildStdin>,
    server: ServerSettings,
}

fn err(e: impl std::fmt::Display) -> SemanticError {
    SemanticError::Embed(format!("the built-in model: {e}"))
}

impl LocalModel {
    /// Loads `model` from `data_dir` (downloaded already).
    ///
    /// # Errors
    ///
    /// When it isn't downloaded, there is no llama.cpp, the model can't be
    /// loaded, or `stop` says so.
    pub fn load(
        model: SummaryModel,
        data_dir: &Path,
        graphics: Graphics,
        stop: &dyn Fn() -> bool,
    ) -> Result<LocalModel, SemanticError> {
        if !model.is_downloaded(data_dir) {
            return Err(err(format!("{} isn't downloaded", model.display_name())));
        }
        let program = find_server().ok_or_else(|| {
            err(
                "this Blossom came without llama.cpp; install it (llama-server on the PATH) or \
                 choose a server in Settings → Import",
            )
        })?;
        let file = model.dir(data_dir).join(model.file().file.name);
        LocalModel::start(model, &program, &file, graphics, stop)
    }

    fn start(
        model: SummaryModel,
        program: &Path,
        file: &Path,
        graphics: Graphics,
        stop: &dyn Fn() -> bool,
    ) -> Result<LocalModel, SemanticError> {
        // A port nobody uses now; the key keeps others out, and tells our
        // server from one that took the port in between.
        let port = TcpListener::bind("127.0.0.1:0")?.local_addr()?.port();
        let key = format!("{:016x}{:016x}", random(), random());
        let mut run = Command::new("/bin/sh");
        run.args(["-c", KEEPER, "sh"])
            .arg(program)
            .arg("--model")
            .arg(file)
            .args(["--host", "127.0.0.1", "--port", &port.to_string()])
            .args(["--ctx-size", &CONTEXT.to_string(), "--parallel", "1"])
            .args(["--cache-ram", "0", "--reasoning", "off"])
            .args(["--offline", "--no-ui"]);
        if !graphics.used() {
            run.args(["--device", "none"]);
        }
        let mut keeper = run
            .env("LLAMA_API_KEY", &key)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()?;
        let said = Arc::new(Mutex::new(String::new()));
        if let Some(stderr) = keeper.stderr.take() {
            let said = said.clone();
            std::thread::spawn(move || {
                for line in BufReader::new(stderr).split(b'\n').map_while(Result::ok) {
                    let line = String::from_utf8_lossy(&line).trim().to_string();
                    if line.to_lowercase().contains("error")
                        && let Ok(mut s) = said.lock()
                    {
                        *s = line;
                    }
                }
            });
        }
        let mut loaded = LocalModel {
            model,
            graphics,
            pipe: keeper.stdin.take(),
            keeper,
            server: ServerSettings {
                url: format!("http://127.0.0.1:{port}/v1"),
                model: model.name().into(),
                api_key: Some(key),
            },
        };
        loaded.wait_ready(port, stop).map_err(|e| {
            let said = said.lock().map_or_else(|_| String::new(), |s| s.clone());
            if said.is_empty() {
                err(e)
            } else {
                err(format!("{e} ({said})"))
            }
        })?;
        Ok(loaded)
    }

    /// Waits until the model is loaded.
    fn wait_ready(&mut self, port: u16, stop: &dyn Fn() -> bool) -> Result<(), String> {
        let config = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(2)))
            .build();
        let agent = ureq::Agent::new_with_config(config);
        let since = Instant::now();
        loop {
            if stop() {
                return Err("stopped".into());
            }
            if let Some(status) = self.keeper.try_wait().map_err(|e| e.to_string())? {
                return Err(format!("llama.cpp ended while loading it ({status})"));
            }
            // 503 while it loads.
            if agent
                .get(format!("http://127.0.0.1:{port}/health"))
                .call()
                .is_ok()
            {
                return Ok(());
            }
            if since.elapsed() > LOAD {
                return Err("loading took too long".into());
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    /// Whether it is `model`, run on what `graphics` says, and still
    /// running.
    pub fn is(&mut self, model: SummaryModel, graphics: Graphics) -> bool {
        self.model == model
            && self.graphics == graphics
            && matches!(self.keeper.try_wait(), Ok(None))
    }
}

impl Chat for LocalModel {
    fn chat(
        &self,
        request: &Request<'_>,
        written: &mut dyn FnMut(&str),
        stop: &dyn Fn() -> bool,
    ) -> Result<String, SemanticError> {
        ask(&self.server, true, request, written, stop)
    }
}

impl Drop for LocalModel {
    fn drop(&mut self) {
        self.pipe = None;
        // Gone, and its memory with it, before another model loads.
        let _ = self.keeper.wait();
    }
}

fn random() -> u64 {
    // Seeded by the system for each `RandomState`.
    RandomState::new().build_hasher().finish()
}

/// Where Blossom's packages put `llama-server`, else one on the PATH.
#[must_use]
pub fn find_server() -> Option<PathBuf> {
    let own = std::env::current_exe()
        .ok()
        .and_then(|e| e.canonicalize().ok())
        .and_then(|e| e.parent().map(places))
        .unwrap_or_default();
    std::env::var_os("BLOSSOM_LLAMA_DIR")
        .map(PathBuf::from)
        .into_iter()
        .chain(own)
        .chain(
            std::env::var_os("PATH")
                .iter()
                .flat_map(std::env::split_paths),
        )
        .map(|d| d.join("llama-server"))
        .find(|p| p.is_file())
}

/// The folders to look in for a program in `bin`: a Linux prefix, a macOS
/// app, and a build folder (`target/release`, `target/<triple>/release`;
/// `make llama` fills `target/llama`).
fn places(bin: &Path) -> Vec<PathBuf> {
    [
        "../lib/blossom/llama",
        "../Resources/llama",
        "../llama",
        "../../llama",
    ]
    .iter()
    .map(|p| bin.join(p))
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A stand-in for `llama-server` that writes its process id and waits.
    fn stand_in(dir: &Path, script: &str) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let p = dir.join("llama-server");
        std::fs::write(&p, format!("#!/bin/sh\n{script}\n")).unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
        p
    }

    fn alive(pid: &str) -> bool {
        Command::new("kill")
            .args(["-0", pid])
            .stderr(Stdio::null())
            .status()
            .unwrap()
            .success()
    }

    #[test]
    fn a_model_that_does_not_load_says_why() {
        let dir = tempfile::tempdir().unwrap();
        let p = stand_in(
            dir.path(),
            "echo 'error: bad model file' >&2; sleep 0.2; exit 3",
        );
        let e = LocalModel::start(SummaryModel::SmolLm3, &p, &p, Graphics::Never, &|| false)
            .unwrap_err()
            .to_string();
        assert!(e.contains("ended while loading"), "{e}");
        assert!(e.contains("bad model file"), "{e}");
    }

    #[test]
    fn stopping_ends_the_server() {
        // S36 R2.
        let dir = tempfile::tempdir().unwrap();
        let pid = dir.path().join("pid");
        let p = stand_in(
            dir.path(),
            &format!("echo $$ > '{}'; exec sleep 60", pid.display()),
        );
        let written = || std::fs::read_to_string(&pid).is_ok_and(|s| s.ends_with('\n'));
        let e = LocalModel::start(SummaryModel::SmolLm3, &p, &p, Graphics::Never, &written)
            .unwrap_err();
        assert!(e.to_string().contains("stopped"), "{e}");
        let pid = std::fs::read_to_string(&pid).unwrap();
        assert!(!alive(pid.trim()));
    }

    #[test]
    fn found_beside_the_program() {
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join("usr/bin");
        let lib = dir.path().join("usr/lib/blossom/llama");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::create_dir_all(&lib).unwrap();
        stand_in(&lib, "");
        assert!(
            places(&bin)
                .iter()
                .any(|p| p.join("llama-server").is_file())
        );
    }

    /// Whether any run of 4 words (or, without spaces, 8 characters)
    /// comes back in `text`: a sign of a model going round in circles.
    fn repeats(text: &str) -> bool {
        let lower = text.to_lowercase();
        let words: Vec<&str> = lower.split_whitespace().collect();
        let grams: Vec<String> = if words.len() > 8 {
            words.windows(4).map(|w| w.join(" ")).collect()
        } else {
            let chars: Vec<char> = lower.chars().filter(|c| !c.is_whitespace()).collect();
            chars.windows(8).map(|w| w.iter().collect()).collect()
        };
        // Overlapping windows of one phrase don't count: only a later one.
        let gap = if words.len() > 8 { 4 } else { 8 };
        grams
            .iter()
            .enumerate()
            .any(|(i, g)| grams.iter().skip(i + gap).any(|h| h == g))
    }

    #[test]
    fn repetition_is_found() {
        assert!(repeats(
            "The rent is due. The rent is due in March. The rent is due in March again."
        ));
        assert!(!repeats(
            "The society sets rules for plot holders: hoses after 6 pm, no bonfires, rent by 1 March."
        ));
    }

    /// Runs the real model when `BLOSSOM_SUMMARY_GGUF` names its file (and
    /// `BLOSSOM_LLAMA_DIR` llama.cpp's folder, unless `make llama` ran).
    /// Prints each summary with its time, for the summary test set (S20
    /// design).
    #[test]
    fn summaries_from_a_real_model() {
        let Some(file) = std::env::var_os("BLOSSOM_SUMMARY_GGUF") else {
            return;
        };
        let program = find_server().unwrap();
        let never = || false;
        let m = LocalModel::start(
            SummaryModel::SmolLm3,
            &program,
            Path::new(&file),
            Graphics::Never,
            &never,
        )
        .unwrap();
        let tags: Vec<String> = ["finance", "garden", "work", "health", "travel", "home"]
            .map(String::from)
            .to_vec();
        let mut failed = Vec::new();
        for (title, text, must) in crate::summary::tests::SET {
            let t = Instant::now();
            let sum = crate::summarise(&m, title, text, &tags, &never).unwrap();
            println!(
                "--- {title} ({:.1} s)\n{}\ntags: {:?}",
                t.elapsed().as_secs_f32(),
                sum.org(),
                sum.tags
            );
            let named = must
                .iter()
                .any(|w| sum.text.to_lowercase().contains(&w.to_lowercase()));
            let mut why = Vec::new();
            for (bad, what) in [
                (!named, "misses the subject"),
                (text.contains(&sum.text), "copies"),
                (sum.text.chars().count() > 700, "too long"),
                (repeats(&sum.text), "repeats itself"),
                (sum.tags.is_empty(), "no tags"),
                (sum.points.is_empty(), "no key points"),
                (
                    text.contains('ы') != sum.text.contains(|c: char| ('а'..='я').contains(&c)),
                    "the wrong language",
                ),
                (
                    // Asked of the reader, not of the sender.
                    sum.actions
                        .iter()
                        .any(|a| a.starts_with("Anna") || a.starts_with("Мария")),
                    "the wrong person has to act",
                ),
                (
                    title.starts_with("Office") && !sum.actions.is_empty(),
                    "makes up something to do",
                ),
            ] {
                if bad {
                    why.push(what);
                }
            }
            if !why.is_empty() {
                println!("FAILED: {}", why.join(", "));
                failed.push(*title);
            }
        }
        assert_eq!(failed, Vec::<&str>::new());
    }
}
