//! Outside programs that read old document formats (S20 R14): pandoc for
//! `.rtf`; antiword, catdoc or `LibreOffice` for a `.doc` Blossom can't
//! read itself (Word 95 and older, S25 R7); and Tesseract for scans (R13).
//! Each is used only when it is on PATH, and is stopped after [`LIMIT`].

use std::fmt::Write as _;
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use blossom_import::document::{Extracted, Problem, from_text};
use blossom_import::scan::Picture;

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

/// The text of the `.doc` or `.rtf` file at `path` (`ext` is its kind),
/// which is alone in a private folder. [`Problem::NeedsPandoc`] or
/// [`Problem::NeedsDocTool`] when no program that reads it is installed;
/// [`Problem::Broken`] or [`Problem::DocUnreadable`] when they fail.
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
        // A profile of its own: without one, a LibreOffice the user has
        // open takes the job and this one exits with nothing (S25 R7).
        let profile = path.with_file_name("libreoffice-profile");
        cmd.arg(format!("-env:UserInstallation={}", file_url(&profile)))
            .args(["--headless", "--cat"])
            .arg(path);
        if let Some(t) = run(cmd).filter(|t| !t.trim().is_empty()) {
            return from_text(&t);
        }
    }
    failed(if tried {
        Problem::DocUnreadable
    } else {
        Problem::NeedsDocTool
    })
}

/// `path` as a `file://` URL, as `LibreOffice` takes it.
fn file_url(path: &Path) -> String {
    let path = path.to_string_lossy().replace('\\', "/");
    let mut out = String::from(if path.starts_with('/') {
        "file://"
    } else {
        "file:///"
    });
    for b in path.bytes() {
        if b.is_ascii_alphanumeric() || b"/-_.~:".contains(&b) {
            out.push(char::from(b));
        } else {
            let _ = write!(out, "%{b:02X}");
        }
    }
    out
}

/// Tesseract, found on PATH (S20 R13).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tesseract {
    program: PathBuf,
}

impl Tesseract {
    /// Tesseract when it is on PATH.
    #[must_use]
    pub fn find() -> Option<Tesseract> {
        find("tesseract").map(|program| Tesseract { program })
    }

    /// Its installed languages (`eng`, `rus`, …), without `osd` (page
    /// layout, not a language).
    #[must_use]
    pub fn languages(&self) -> Vec<String> {
        let mut cmd = Command::new(&self.program);
        cmd.arg("--list-langs");
        run(cmd)
            .unwrap_or_default()
            .lines()
            .skip_while(|l| !l.ends_with(':') && !l.contains("languages"))
            .skip(1)
            .map(str::trim)
            .filter(|l| !l.is_empty() && *l != "osd" && !l.contains(' '))
            .map(String::from)
            .collect()
    }

    /// The text Tesseract reads in `picture`, in `languages` (all it has
    /// when empty). `None` when it fails or takes longer than [`LIMIT`].
    #[must_use]
    pub fn read(&self, picture: &Picture, languages: &[String]) -> Option<String> {
        let dir = std::env::temp_dir().join(format!(
            "blossom-ocr-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        crate::import::private_dir(&dir).ok()?;
        let file = dir.join("page.pgm");
        let text = if std::fs::write(&file, picture.pgm()).is_ok() {
            let langs = if languages.is_empty() {
                self.languages()
            } else {
                languages.to_vec()
            };
            let mut cmd = Command::new(&self.program);
            cmd.arg(&file).arg("stdout");
            if !langs.is_empty() {
                cmd.arg("-l").arg(langs.join("+"));
            }
            run(cmd)
        } else {
            None
        };
        let _ = std::fs::remove_dir_all(&dir);
        text
    }
}

/// Tells temporary folders apart within this process.
static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg(unix)]
    fn tesseract_is_given_the_page_and_languages() {
        // S20 R13: a stand-in that lists languages, or echoes its arguments
        // and the picture's header.
        use std::os::unix::fs::PermissionsExt as _;
        let dir = tempfile::tempdir().unwrap();
        let program = dir.path().join("tesseract");
        std::fs::write(
            &program,
            "#!/bin/sh\nif [ \"$1\" = --list-langs ]; then\n\
             printf 'List of available languages in \"/usr/share/tessdata/\" (3):\\neng\\nosd\\nrus\\n'\n\
             else echo \"$2 $3 $4\"; head -c 2 \"$1\"; fi\n",
        )
        .unwrap();
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
        let t = Tesseract { program };
        assert_eq!(t.languages(), ["eng", "rus"]);
        let page = Picture {
            width: 1,
            height: 1,
            grey: vec![0],
        };
        assert_eq!(t.read(&page, &[]).as_deref(), Some("stdout -l eng+rus\nP5"));
        assert_eq!(
            t.read(&page, &["deu".to_string()]).as_deref(),
            Some("stdout -l deu\nP5")
        );
    }

    #[test]
    fn libreoffice_gets_a_profile_url() {
        // S25 R7.
        assert_eq!(
            file_url(Path::new("/tmp/blossom import/é.doc")),
            "file:///tmp/blossom%20import/%C3%A9.doc"
        );
        assert_eq!(
            file_url(Path::new(r"C:\Users\Ann\x")),
            "file:///C:/Users/Ann/x"
        );
    }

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
