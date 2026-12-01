//! Summaries of imported files, in the background (S20 R11): a thread of
//! its own that keeps the summary model loaded between imports and lets
//! it go after [`IDLE`], so its memory comes back. A scan is read first
//! (R13), and its text is summarised with the rest.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use blossom_semantic::ocr::{OcrEngine, OcrProgress};
use blossom_semantic::{Summarizer, Summary};
use blossom_vault::ScanPages;
use iced::futures::channel::oneshot;

/// How long an unused model stays loaded.
const IDLE: Duration = Duration::from_mins(5);

/// A scan to read before summarising (S20 R13).
#[derive(Debug)]
pub struct ScanJob {
    /// The engine.
    pub engine: OcrEngine,
    /// The stored copy of the file.
    pub file: PathBuf,
    /// What to read in it.
    pub pages: ScanPages,
    /// Where the text goes for search (`<index dir>/text/<sha256>.txt`).
    pub cache: Option<PathBuf>,
    /// How far reading has got, for the line above the entry.
    pub progress: Arc<Mutex<Option<OcrProgress>>>,
}

/// What a job gave.
#[derive(Clone, Debug)]
pub struct Outcome {
    /// The text read from the scan, or why there is none; `None` when
    /// there was no scan.
    pub read: Option<Result<String, String>>,
    /// The summary, or why there is none; `None` when none was wanted or
    /// there was no text.
    pub summary: Option<Result<Summary, String>>,
}

/// One summary to write.
pub struct Job {
    /// What writes it: a built-in model, a server, or Off for a job that
    /// only reads a scan.
    pub how: Summarizer,
    /// Where built-in models are kept.
    #[cfg_attr(not(feature = "builtin-model"), allow(dead_code))] // no models
    pub data_dir: PathBuf,
    /// The entry's title.
    pub title: String,
    /// The file's text.
    pub text: String,
    /// The vault's tags, most used first.
    pub tags: Vec<String>,
    /// A scan to read first.
    pub scan: Option<ScanJob>,
    /// Set when the entry is saved or discarded.
    pub cancel: Arc<AtomicBool>,
    /// Where the outcome goes.
    pub done: oneshot::Sender<Outcome>,
}

/// The summary thread, started with the first job.
#[derive(Default)]
pub struct Summaries {
    jobs: Option<Sender<Job>>,
}

impl std::fmt::Debug for Summaries {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Summaries")
            .field("running", &self.jobs.is_some())
            .finish()
    }
}

impl Summaries {
    /// Queues `job`, starting the thread if it isn't running.
    pub fn send(&mut self, job: Job) {
        let job = match self.jobs.as_ref() {
            Some(tx) => match tx.send(job) {
                Ok(()) => return,
                // The thread ended (it panicked): start another.
                Err(mpsc::SendError(job)) => job,
            },
            None => job,
        };
        let (tx, rx) = mpsc::channel::<Job>();
        let _ = tx.send(job);
        self.jobs = Some(tx);
        std::thread::Builder::new()
            .name("summaries".into())
            .spawn(move || {
                let mut loaded = Loaded::default();
                loop {
                    match rx.recv_timeout(IDLE) {
                        Ok(job) => {
                            let r = loaded.run(&job);
                            let _ = job.done.send(r);
                        }
                        Err(RecvTimeoutError::Timeout) => loaded = Loaded::default(),
                        Err(RecvTimeoutError::Disconnected) => break,
                    }
                }
            })
            .ok();
    }
}

/// The model the thread holds.
#[derive(Default)]
struct Loaded {
    #[cfg(feature = "builtin-model")]
    model: Option<blossom_semantic::Summariser>,
}

impl Loaded {
    fn run(&mut self, job: &Job) -> Outcome {
        let stop = || job.cancel.load(Ordering::Relaxed);
        let read = job.scan.as_ref().map(|s| read(s, &job.data_dir, &stop));
        let mut text = job.text.trim().to_string();
        if let Some(Ok(t)) = &read
            && !t.is_empty()
        {
            if !text.is_empty() {
                text.push_str("\n\n");
            }
            text.push_str(t);
        }
        let summary = (job.how != Summarizer::Off && !text.is_empty()).then(|| {
            if stop() {
                return Err("stopped".into());
            }
            match &job.how {
                Summarizer::Server(settings) => {
                    blossom_semantic::summarise_with_server(settings, &job.title, &text, &job.tags)
                        .map_err(|e| e.to_string())
                }
                Summarizer::Off => Err("summaries are off".into()),
                Summarizer::Builtin(model) => self.builtin(*model, job, &text, &stop),
            }
        });
        Outcome { read, summary }
    }

    #[cfg(feature = "builtin-model")]
    fn builtin(
        &mut self,
        model: blossom_semantic::SummaryModel,
        job: &Job,
        text: &str,
        stop: &dyn Fn() -> bool,
    ) -> Result<Summary, String> {
        if self.model.as_ref().is_none_or(|m| m.model() != model) {
            // The old one goes first: two at once may not fit in memory.
            self.model = None;
            self.model = Some(
                blossom_semantic::Summariser::load(model, &job.data_dir)
                    .map_err(|e| e.to_string())?,
            );
        }
        let m = self.model.as_mut().ok_or("no model")?;
        m.summarise(&job.title, text, &job.tags, stop)
            .map_err(|e| e.to_string())
    }

    #[cfg(not(feature = "builtin-model"))]
    #[allow(clippy::unused_self)] // the same shape as with built-in models
    fn builtin(
        &mut self,
        _: blossom_semantic::SummaryModel,
        _: &Job,
        _: &str,
        _: &dyn Fn() -> bool,
    ) -> Result<Summary, String> {
        Err("this build has no built-in models; choose a server in Settings → Import".into())
    }
}

/// Reads `scan`, and keeps what it found for search.
fn read(
    scan: &ScanJob,
    data_dir: &std::path::Path,
    stop: &dyn Fn() -> bool,
) -> Result<String, String> {
    let too_big = std::fs::metadata(&scan.file)
        .map_err(|e| e.to_string())?
        .len()
        > crate::worker::MAX_IMPORT;
    if too_big {
        return Err("the file is larger than 100 MB".into());
    }
    let bytes = std::fs::read(&scan.file).map_err(|e| e.to_string())?;
    let text =
        blossom_semantic::ocr::read_scan(&scan.engine, data_dir, &bytes, &scan.pages, &mut |p| {
            if let Ok(mut slot) = scan.progress.lock() {
                *slot = Some(p);
            }
            if stop() {
                std::ops::ControlFlow::Break(())
            } else {
                std::ops::ControlFlow::Continue(())
            }
        })?;
    if !text.is_empty()
        && let Some(cache) = &scan.cache
        && let Some(dir) = cache.parent()
        && std::fs::create_dir_all(dir).is_ok()
    {
        let tmp = cache.with_extension("tmp");
        if std::fs::write(&tmp, &text).is_ok() {
            let _ = std::fs::rename(&tmp, cache);
        }
    }
    Ok(text)
}

#[cfg(all(test, feature = "builtin-model"))]
mod tests {
    use super::*;

    /// A real job through the thread, when `BLOSSOM_SUMMARY_DATA` names a
    /// data folder with the default model downloaded.
    #[test]
    fn a_real_summary_through_the_thread() {
        let Some(data_dir) = std::env::var_os("BLOSSOM_SUMMARY_DATA") else {
            return;
        };
        let (done, answer) = oneshot::channel();
        let mut s = Summaries::default();
        s.send(Job {
            how: Summarizer::Builtin(blossom_semantic::SummaryModel::SmolLm3),
            data_dir: PathBuf::from(data_dir),
            title: "Seed order".into(),
            text: "Order 551 from Green Seeds Ltd: 3 packets of runner beans, \
                   2 of peas, EUR 14.50, sent on 2 March 2027."
                .into(),
            tags: vec!["garden".into(), "finance".into()],
            scan: None,
            cancel: Arc::new(AtomicBool::new(false)),
            done,
        });
        let outcome = iced::futures::executor::block_on(answer).unwrap();
        assert!(outcome.read.is_none());
        let summary = outcome.summary.unwrap().unwrap();
        println!("{summary:?}");
        assert!(summary.text.to_lowercase().contains("seed"), "{summary:?}");
        assert_ne!(summary.tags, Vec::<String>::new());
    }

    /// A scan read through the thread (S20 R13), with summaries off, when
    /// `BLOSSOM_OCR_DATA` is a data folder and `BLOSSOM_OCR_SAMPLES` holds
    /// `scan.pdf` (see `blossom_semantic::ocr`'s test).
    #[test]
    fn a_real_scan_through_the_thread() {
        let (Some(data_dir), Some(samples)) = (
            std::env::var_os("BLOSSOM_OCR_DATA"),
            std::env::var_os("BLOSSOM_OCR_SAMPLES"),
        ) else {
            return;
        };
        let cache = tempfile::tempdir().unwrap();
        let cached = cache.path().join("text/abc.txt");
        let progress = Arc::new(Mutex::new(None));
        let (done, answer) = oneshot::channel();
        let mut s = Summaries::default();
        s.send(Job {
            how: Summarizer::Off,
            data_dir: PathBuf::from(data_dir),
            title: "Scan".into(),
            text: String::new(),
            tags: Vec::new(),
            scan: Some(ScanJob {
                engine: OcrEngine::Builtin,
                file: PathBuf::from(samples).join("scan.pdf"),
                pages: ScanPages::Pdf(vec![1]),
                cache: Some(cached.clone()),
                progress: progress.clone(),
            }),
            cancel: Arc::new(AtomicBool::new(false)),
            done,
        });
        let outcome = iced::futures::executor::block_on(answer).unwrap();
        let text = outcome.read.unwrap().unwrap();
        assert!(text.contains("ACME"), "{text}");
        assert!(outcome.summary.is_none());
        assert_eq!(std::fs::read_to_string(cached).unwrap(), text);
        assert_eq!(*progress.lock().unwrap(), Some(OcrProgress::Page(1, 1)));
    }
}
