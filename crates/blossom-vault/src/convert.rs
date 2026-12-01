//! Outside programs that read old document formats (S20 R14): pandoc for
//! `.rtf`; antiword, catdoc or `LibreOffice` for `.doc`. Each is used only
//! when it is on PATH, and is stopped after [`LIMIT`].

use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use blossom_import::document::{Extracted, Problem, from_text};

/// How long an outside program may take.
pub const LIMIT: Duration = Duration::from_secs(60);

/// `program` on PATH, if it is there.
#[must_use]
pub fn find(program: &str) -> Option<PathBuf> {
    let names: Vec<String> = if cfg!(windows) {
        vec![format!("{program}.exe"), program.to_string()]
    } else {
        vec![program.to_string()]
    };
    let mut dirs: Vec<PathBuf> =
        std::env::var_os("PATH").map_or_else(Vec::new, |p| std::env::split_paths(&p).collect());
    // Homebrew and the LibreOffice app, which a macOS app's PATH misses.
    if cfg!(target_os = "macos") {
        dirs.extend(
            [
                "/opt/homebrew/bin",
                "/usr/local/bin",
                "/Applications/LibreOffice.app/Contents/MacOS",
            ]
            .map(PathBuf::from),
        );
    }
    dirs.iter()
        .flat_map(|d| names.iter().map(move |n| d.join(n)))
        .find(|p| p.is_file())
}

/// Runs `cmd` for at most [`LIMIT`]; its output when it succeeds.
fn run(mut cmd: Command) -> Option<String> {
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut stdout = child.stdout.take()?;
    // Read on another thread so a full pipe can't stall the program.
    let reader = std::thread::spawn(move || {
        let mut out = Vec::new();
        let _ = (&mut stdout).take(64 * 1024 * 1024).read_to_end(&mut out);
        out
    });
    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if start.elapsed() < LIMIT => {
                std::thread::sleep(Duration::from_millis(20));
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    };
    let out = reader.join().ok()?;
    status
        .success()
        .then(|| String::from_utf8_lossy(&out).into_owned())
}

/// The text of the `.doc` or `.rtf` file at `path` (`ext` is its kind).
/// [`Problem::NeedsPandoc`] or [`Problem::NeedsDocTool`] when no program
/// that reads it is installed; [`Problem::Broken`] when it fails.
#[must_use]
pub fn outside(path: &Path, ext: &str) -> Extracted {
    let failed = |problem| Extracted {
        problem: Some(problem),
        ..Extracted::default()
    };
    if ext == "rtf" {
        let Some(pandoc) = find("pandoc") else {
            return failed(Problem::NeedsPandoc);
        };
        let mut cmd = Command::new(pandoc);
        cmd.args(["-f", "rtf", "-t", "plain", "--wrap=none"])
            .arg(path);
        return run(cmd).map_or_else(|| failed(Problem::Broken), |t| from_text(&t));
    }
    let mut tried = false;
    if let Some(p) = find("antiword") {
        tried = true;
        let mut cmd = Command::new(p);
        cmd.args(["-w", "0"]).arg(path);
        if let Some(t) = run(cmd).filter(|t| !t.trim().is_empty()) {
            return from_text(&t);
        }
    }
    if let Some(p) = find("catdoc") {
        tried = true;
        let mut cmd = Command::new(p);
        cmd.args(["-w", "-d", "utf-8"]).arg(path);
        if let Some(t) = run(cmd).filter(|t| !t.trim().is_empty()) {
            return from_text(&t);
        }
    }
    if let Some(p) = find("soffice").or_else(|| find("libreoffice")) {
        tried = true;
        let mut cmd = Command::new(p);
        cmd.args(["--headless", "--cat"]).arg(path);
        if let Some(t) = run(cmd).filter(|t| !t.trim().is_empty()) {
            return from_text(&t);
        }
    }
    failed(if tried {
        Problem::Broken
    } else {
        Problem::NeedsDocTool
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn programs_are_found_and_stopped() {
        assert!(find("no-such-program-blossom").is_none());
        #[cfg(unix)]
        {
            assert!(find("sh").is_some());
            let mut cmd = Command::new("sh");
            cmd.args(["-c", "printf 'Minutes\\n\\nAll present.'"]);
            assert_eq!(run(cmd).as_deref(), Some("Minutes\n\nAll present."));
            let mut cmd = Command::new("sh");
            cmd.args(["-c", "exit 3"]);
            assert_eq!(run(cmd), None);
        }
    }

    #[test]
    fn an_rtf_through_pandoc_when_there() {
        // S20 R14: skipped where pandoc isn't installed.
        if find("pandoc").is_none() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.rtf");
        std::fs::write(
            &path,
            r"{\rtf1\ansi {\b Seed order}\par Beans and peas.\par}",
        )
        .unwrap();
        let d = outside(&path, "rtf");
        assert_eq!(d.title.as_deref(), Some("Seed order"));
        assert_eq!(d.text, "Seed order\n\nBeans and peas.");
    }
}
