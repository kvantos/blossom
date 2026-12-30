//! Downloading a built-in model's pinned files from Hugging Face.
//!
//! Each file is streamed to `<name>.part` while it is hashed, and renamed
//! into place only when its size and SHA-256 match, so a broken or stopped
//! download never looks finished. Files already in place are kept.

use std::fs;
use std::io::{Read, Write};
use std::ops::ControlFlow;
use std::path::Path;
use std::time::Duration;

use sha2::{Digest, Sha256};

use crate::SemanticError;
use crate::model::{Model, ModelFile};

/// Bytes downloaded so far, of the model's total, and the step reached
/// when this call marks one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DownloadProgress {
    /// Bytes in place or received.
    pub done: u64,
    /// The model's total size.
    pub total: u64,
    /// A step worth telling the user about; `None` for plain progress.
    pub step: Option<Step>,
}

/// A step of a download, for a log of what happened.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    /// About to contact this host.
    Connecting(String),
    /// Fetching a file of this many bytes.
    Fetching(String, u64),
    /// A file arrived and matched its size and SHA-256.
    Verified(String),
    /// A file was already there in full, so it isn't fetched again.
    AlreadyThere(String),
}

/// Downloads `model` into `model.dir(data_dir)`. `progress` hears now and
/// then; returning `Break` stops, and a later call carries on from the
/// files already finished.
///
/// # Errors
///
/// On network or disk errors, a checksum mismatch, or when stopped
/// (`SemanticError::Embed("download stopped")`).
pub fn download(
    model: Model,
    data_dir: &Path,
    progress: &mut dyn FnMut(DownloadProgress) -> ControlFlow<()>,
) -> Result<(), SemanticError> {
    let base = format!(
        "https://huggingface.co/{}/resolve/{}",
        model.repo(),
        model.revision()
    );
    download_files(&base, model.files(), &model.dir(data_dir), progress)
}

/// Installs `model` from a folder the user downloaded it to (spec S16
/// R8): each file must have its pinned size and SHA-256; each is copied
/// to a `.part` file and renamed into place, so a half-copied model never
/// counts as there.
///
/// # Errors
///
/// A missing file, one with another size or checksum (named, so the user
/// knows which to fetch again), or a disk error.
pub fn install_from(model: Model, from: &Path, data_dir: &Path) -> Result<(), SemanticError> {
    install_files(model.files(), from, &model.dir(data_dir)).map_err(|e| match e {
        SemanticError::Embed(why) => SemanticError::Embed(format!(
            "{why} (the {} model, revision {})",
            model.display_name(),
            &model.revision()[..7]
        )),
        e => e,
    })
}

/// Installs a summary model from a folder (S26 R2), like [`install_from`].
/// Its files come from different repositories, so a missing one is named
/// with its own (R2a), before the large one is hashed.
///
/// # Errors
///
/// As [`install_from`].
pub fn install_summary_from(
    model: crate::SummaryModel,
    from: &Path,
    data_dir: &Path,
) -> Result<(), SemanticError> {
    for f in model.files() {
        if !from.join(f.file.name).is_file() {
            return Err(SemanticError::Embed(format!(
                "{} has no {}; download it from huggingface.co/{} and put it there",
                from.display(),
                f.file.name,
                f.repo
            )));
        }
    }
    let files = model.files().map(|f| f.file);
    install_files(&files, from, &model.dir(data_dir))
}

/// Checks `files` in `from` and copies them into `dir`.
fn install_files(files: &[ModelFile], from: &Path, dir: &Path) -> Result<(), SemanticError> {
    for f in files {
        let src = from.join(f.name);
        let size = fs::metadata(&src)
            .map_err(|_| SemanticError::Embed(format!("{} has no {}", from.display(), f.name)))?
            .len();
        if size != f.size {
            return Err(SemanticError::Embed(format!(
                "{} is {size} bytes, not the expected {}",
                f.name, f.size
            )));
        }
        let mut hash = Sha256::new();
        let mut input = fs::File::open(&src)?;
        let mut buf = vec![0; 256 * 1024];
        loop {
            let n = input.read(&mut buf)?;
            if n == 0 {
                break;
            }
            hash.update(&buf[..n]);
        }
        if hex(&hash.finalize()) != f.sha256 {
            return Err(SemanticError::Embed(format!(
                "{} doesn't match the expected checksum; download it again",
                f.name
            )));
        }
    }
    fs::create_dir_all(dir)?;
    for f in files {
        let part = dir.join(format!("{}.part", f.name));
        fs::copy(from.join(f.name), &part)?;
        fs::rename(&part, dir.join(f.name))?;
    }
    Ok(())
}

/// Downloads `files` from `base/<name>` into `dir`.
fn download_files(
    base: &str,
    files: &[ModelFile],
    dir: &Path,
    progress: &mut dyn FnMut(DownloadProgress) -> ControlFlow<()>,
) -> Result<(), SemanticError> {
    let sources: Vec<(&str, ModelFile)> = files.iter().map(|f| (base, *f)).collect();
    fetch(&sources, dir, progress)
}

/// Downloads a summary model (S20 R15): its weights and tokenizer come
/// from different repositories.
///
/// # Errors
///
/// As [`download`].
pub fn download_summary(
    model: crate::SummaryModel,
    data_dir: &Path,
    progress: &mut dyn FnMut(DownloadProgress) -> ControlFlow<()>,
) -> Result<(), SemanticError> {
    let bases: Vec<(String, ModelFile)> =
        model.files().iter().map(|f| (f.base(), f.file)).collect();
    let sources: Vec<(&str, ModelFile)> = bases.iter().map(|(b, f)| (b.as_str(), *f)).collect();
    fetch(&sources, &model.dir(data_dir), progress)
}

/// Downloads the built-in OCR models (S20 R13) into
/// [`crate::ocr::ocr_dir`], like [`download`].
///
/// # Errors
///
/// As [`download`].
pub fn download_ocr(
    data_dir: &Path,
    progress: &mut dyn FnMut(DownloadProgress) -> ControlFlow<()>,
) -> Result<(), SemanticError> {
    let sources: Vec<(&str, ModelFile)> = crate::ocr::OCR_FILES
        .iter()
        .map(|f| (crate::ocr::OCR_BASE, *f))
        .collect();
    fetch(&sources, &crate::ocr::ocr_dir(data_dir), progress)
}

/// Downloads each `(base, file)` from `base/<name>` into `dir`.
fn fetch(
    sources: &[(&str, ModelFile)],
    dir: &Path,
    progress: &mut dyn FnMut(DownloadProgress) -> ControlFlow<()>,
) -> Result<(), SemanticError> {
    fs::create_dir_all(dir)?;
    let config = ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(20)))
        .timeout_recv_body(Some(Duration::from_secs(60)))
        .build();
    let agent = ureq::Agent::new_with_config(config);
    let total = sources.iter().map(|(_, f)| f.size).sum();
    let mut done = 0;
    let tell =
        |progress: &mut dyn FnMut(DownloadProgress) -> ControlFlow<()>, done: u64, step: Step| {
            let _ = progress(DownloadProgress {
                done,
                total,
                step: Some(step),
            });
        };
    let mut connected = false;
    for &(base, f) in sources {
        let path = dir.join(f.name);
        if fs::metadata(&path).is_ok_and(|m| m.len() == f.size) {
            done += f.size;
            tell(progress, done, Step::AlreadyThere(f.name.to_string()));
            continue;
        }
        if !connected {
            connected = true;
            let host = base
                .split("://")
                .nth(1)
                .and_then(|rest| rest.split('/').next())
                .unwrap_or(base);
            tell(progress, done, Step::Connecting(host.to_string()));
        }
        tell(progress, done, Step::Fetching(f.name.to_string(), f.size));
        let url = format!("{base}/{}", f.name);
        let fail = |what: String| SemanticError::Embed(format!("downloading {url}: {what}"));
        let resp = agent.get(&url).call().map_err(|e| fail(e.to_string()))?;
        let mut body = resp.into_body().into_reader();
        let part = dir.join(format!("{}.part", f.name));
        let mut out = fs::File::create(&part)?;
        let mut hash = Sha256::new();
        let mut got: u64 = 0;
        let mut buf = vec![0; 256 * 1024];
        let result = loop {
            let n = match body.read(&mut buf) {
                Ok(0) => break Ok(()),
                Ok(n) => n,
                Err(e) => break Err(fail(e.to_string())),
            };
            got += n as u64;
            if got > f.size {
                break Err(fail(format!("larger than the expected {} bytes", f.size)));
            }
            hash.update(&buf[..n]);
            out.write_all(&buf[..n])?;
            let step = DownloadProgress {
                done: done + got,
                total,
                step: None,
            };
            if progress(step).is_break() {
                break Err(SemanticError::Embed("download stopped".into()));
            }
        };
        let result = result.and_then(|()| {
            let sha = hex(&hash.finalize());
            if got != f.size || sha != f.sha256 {
                return Err(fail(format!(
                    "got {got} bytes with SHA-256 {sha}, expected {} bytes with {}",
                    f.size, f.sha256
                )));
            }
            out.sync_all()?;
            Ok(())
        });
        drop(out);
        if let Err(e) = result {
            let _ = fs::remove_file(&part);
            return Err(e);
        }
        fs::rename(&part, &path)?;
        done += f.size;
        tell(progress, done, Step::Verified(f.name.to_string()));
    }
    let _ = progress(DownloadProgress {
        done,
        total,
        step: None,
    });
    Ok(())
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes.iter().fold(String::new(), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    })
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader};
    use std::net::TcpListener;
    use std::thread;

    use super::*;

    /// Serves `files` (name → bytes) over HTTP until the test ends.
    fn serve(files: Vec<(&'static str, Vec<u8>)>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}/m", listener.local_addr().unwrap());
        thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut first = String::new();
                reader.read_line(&mut first).unwrap();
                loop {
                    let mut line = String::new();
                    reader.read_line(&mut line).unwrap();
                    if line == "\r\n" || line.is_empty() {
                        break;
                    }
                }
                let path = first.split(' ').nth(1).unwrap_or("");
                let found = files.iter().find(|(n, _)| path == format!("/m/{n}"));
                let (status, body) = found.map_or((404, &b""[..]), |(_, b)| (200, &b[..]));
                write!(
                    stream,
                    "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                )
                .unwrap();
                stream.write_all(body).unwrap();
            }
        });
        base
    }

    fn spec(name: &'static str, data: &[u8]) -> ModelFile {
        let sha: &'static str = Box::leak(hex(&Sha256::digest(data)).into_boxed_str());
        ModelFile {
            name,
            size: data.len() as u64,
            sha256: sha,
        }
    }

    fn go(base: &str, files: &[ModelFile], dir: &Path) -> Result<(), SemanticError> {
        download_files(base, files, dir, &mut |_| ControlFlow::Continue(()))
    }

    /// Downloads the real English model into `BLOSSOM_TEST_DOWNLOAD_DIR`
    /// (HTTPS, Hugging Face's redirects, the pinned checksums):
    /// `cargo test -p blossom-semantic --features builtin-model -- --ignored`.
    #[test]
    #[ignore = "downloads 134 MB"]
    fn downloads_the_english_model() {
        let dir = std::env::var("BLOSSOM_TEST_DOWNLOAD_DIR").expect("BLOSSOM_TEST_DOWNLOAD_DIR");
        let dir = Path::new(&dir);
        download(Model::English, dir, &mut |_| ControlFlow::Continue(())).unwrap();
        assert!(Model::English.is_downloaded(dir));
    }

    #[test]
    fn hex_is_lowercase() {
        assert_eq!(
            hex(&Sha256::digest(b"")),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
    }

    #[test]
    fn downloads_checks_and_resumes() {
        let a = b"alpha".to_vec();
        let b = vec![7u8; 600_000];
        let base = serve(vec![("a.json", a.clone()), ("b.bin", b.clone())]);
        let dir = tempfile::tempdir().unwrap();
        let files = [spec("a.json", &a), spec("b.bin", &b)];
        // Stopped part-way: the first file is done, the second isn't.
        let mut calls = 0;
        let r = download_files(&base, &files, dir.path(), &mut |p| {
            assert_eq!(p.total, 600_005);
            calls += 1;
            if p.done > 5 {
                ControlFlow::Break(())
            } else {
                ControlFlow::Continue(())
            }
        });
        assert!(matches!(r, Err(SemanticError::Embed(m)) if m == "download stopped"));
        assert_eq!(fs::read(dir.path().join("a.json")).unwrap(), a);
        assert!(!dir.path().join("b.bin").exists());
        assert!(!dir.path().join("b.bin.part").exists());
        // Carrying on fetches the rest.
        let mut last = None;
        let mut steps = Vec::new();
        download_files(&base, &files, dir.path(), &mut |p| {
            steps.extend(p.step.clone());
            last = Some(p);
            ControlFlow::Continue(())
        })
        .unwrap();
        // The steps, for the app's message log (S12 R7).
        let host = base.split("://").nth(1).unwrap().split('/').next().unwrap();
        assert_eq!(
            steps,
            [
                Step::AlreadyThere("a.json".into()),
                Step::Connecting(host.into()),
                Step::Fetching("b.bin".into(), 600_000),
                Step::Verified("b.bin".into()),
            ]
        );
        assert_eq!(
            last,
            Some(DownloadProgress {
                done: 600_005,
                total: 600_005,
                step: None,
            })
        );
        assert_eq!(fs::read(dir.path().join("b.bin")).unwrap(), b);
        assert!(calls >= 2);
    }

    #[test]
    fn installs_from_a_folder_after_checking() {
        // S16 R8.
        let from = tempfile::tempdir().unwrap();
        let to = tempfile::tempdir().unwrap();
        let a = b"alpha".to_vec();
        let files = [spec("a.json", &a)];
        let e = install_files(&files, from.path(), to.path()).unwrap_err();
        assert!(e.to_string().contains("has no a.json"), "{e}");
        fs::write(from.path().join("a.json"), b"alphx").unwrap();
        let e = install_files(&files, from.path(), to.path()).unwrap_err();
        assert!(e.to_string().contains("checksum"), "{e}");
        fs::write(from.path().join("a.json"), b"alph").unwrap();
        let e = install_files(&files, from.path(), to.path()).unwrap_err();
        assert!(e.to_string().contains("4 bytes"), "{e}");
        assert!(!to.path().join("a.json").exists());
        fs::write(from.path().join("a.json"), &a).unwrap();
        install_files(&files, from.path(), to.path()).unwrap();
        assert_eq!(fs::read(to.path().join("a.json")).unwrap(), a);
        assert!(!to.path().join("a.json.part").exists());
    }

    #[test]
    fn rejects_wrong_content_and_missing_files() {
        let base = serve(vec![("a.json", b"tampered".to_vec())]);
        let dir = tempfile::tempdir().unwrap();
        let mut want = spec("a.json", b"original");
        want.size = 8;
        let err = go(&base, &[want], dir.path()).unwrap_err().to_string();
        assert!(err.contains("SHA-256"), "{err}");
        assert!(!dir.path().join("a.json").exists());
        assert!(!dir.path().join("a.json.part").exists());
        let err = go(&base, &[spec("gone.bin", b"x")], dir.path())
            .unwrap_err()
            .to_string();
        assert!(err.contains("404"), "{err}");
    }

    #[test]
    fn a_summary_model_installs_from_a_folder_only_whole() {
        // S26 R2: the missing file is named, and nothing counts as there.
        let (from, data) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let model = crate::SummaryModel::SmolLm3;
        let e = install_summary_from(model, from.path(), data.path()).unwrap_err();
        assert!(e.to_string().contains(model.files()[0].file.name), "{e}");
        for f in model.files() {
            fs::write(from.path().join(f.file.name), "short").unwrap();
        }
        let e = install_summary_from(model, from.path(), data.path()).unwrap_err();
        assert!(e.to_string().contains("5 bytes"), "{e}");
        assert!(!model.is_downloaded(data.path()));
        assert!(!model.dir(data.path()).exists());
    }

    #[test]
    fn a_missing_summary_file_says_where_it_comes_from() {
        // S26 R2a: the GGUF repository has no tokenizer.json.
        for model in crate::SummaryModel::ALL {
            let (from, data) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
            let [weights, tokenizer] = model.files();
            assert_ne!(weights.repo, tokenizer.repo);
            fs::write(from.path().join(weights.file.name), "short").unwrap();
            let e = install_summary_from(model, from.path(), data.path())
                .unwrap_err()
                .to_string();
            assert!(e.contains("has no tokenizer.json"), "{e}");
            assert!(
                e.contains(&format!("huggingface.co/{} ", tokenizer.repo)),
                "{e}"
            );
            assert!(!e.contains(weights.repo), "{e}");
        }
    }
}
