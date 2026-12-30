//! Summaries of imported files, and answers from the notes (S35), in the
//! background (S20 R11): a thread of
//! its own that keeps the summary model loaded between imports and lets
//! it go after [`IDLE`], so its memory comes back. A scan is read first
//! (R13), and its text is summarised with the rest.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use blossom_semantic::ocr::{OcrEngine, OcrProgress};
use blossom_semantic::{
    Answer, Chat, Graphics, Passage, Summarizer, Summary, SummaryModel, answer, summarise,
};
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
    /// Whether a built-in model uses a graphics card.
    #[cfg_attr(not(feature = "builtin-model"), allow(dead_code))] // no models
    pub graphics: Graphics,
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

/// An answer to write.
pub struct AnswerJob {
    /// What writes it.
    pub how: Summarizer,
    /// Where built-in models are kept.
    #[cfg_attr(not(feature = "builtin-model"), allow(dead_code))] // no models
    pub data_dir: PathBuf,
    /// Whether a built-in model uses a graphics card.
    #[cfg_attr(not(feature = "builtin-model"), allow(dead_code))] // no models
    pub graphics: Graphics,
    /// The question.
    pub question: String,
    /// What to answer it from.
    pub passages: Vec<Passage>,
    /// Gets the answer's words as they come.
    pub written: Arc<Mutex<String>>,
    /// Set when nobody waits for it any more.
    pub cancel: Arc<AtomicBool>,
    /// Where the answer goes.
    pub done: oneshot::Sender<Result<Answer, String>>,
}

/// What the thread does.
enum Work {
    Summary(Job),
    Answer(AnswerJob),
}

/// The summary thread, started with the first job.
#[derive(Default)]
pub struct Summaries {
    jobs: Option<Sender<Work>>,
}

impl std::fmt::Debug for Summaries {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Summaries")
            .field("running", &self.jobs.is_some())
            .finish()
    }
}

impl Summaries {
    /// Queues a summary, starting the thread if it isn't running.
    pub fn send(&mut self, job: Job) {
        self.queue(Work::Summary(job));
    }

    /// Queues an answer.
    pub fn answer(&mut self, job: AnswerJob) {
        self.queue(Work::Answer(job));
    }

    fn queue(&mut self, job: Work) {
        let job = match self.jobs.as_ref() {
            Some(tx) => match tx.send(job) {
                Ok(()) => return,
                // The thread ended (it panicked): start another.
                Err(mpsc::SendError(job)) => job,
            },
            None => job,
        };
        let (tx, rx) = mpsc::channel::<Work>();
        let _ = tx.send(job);
        self.jobs = Some(tx);
        std::thread::Builder::new()
            .name("summaries".into())
            .spawn(move || {
                let mut loaded = Loaded::default();
                loop {
                    match rx.recv_timeout(IDLE) {
                        Ok(Work::Summary(job)) => {
                            let r = loaded.run(&job);
                            let _ = job.done.send(r);
                        }
                        Ok(Work::Answer(job)) => {
                            let r = loaded.answer(&job);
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
    model: Option<blossom_semantic::LocalModel>,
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
            let by = self.chat(&job.how, &job.data_dir, job.graphics, &stop)?;
            summarise(by, &job.title, &text, &job.tags, &stop).map_err(|e| e.to_string())
        });
        Outcome { read, summary }
    }

    fn answer(&mut self, job: &AnswerJob) -> Result<Answer, String> {
        let stop = || job.cancel.load(Ordering::Relaxed);
        if stop() {
            return Err("stopped".into());
        }
        let by = self.chat(&job.how, &job.data_dir, job.graphics, &stop)?;
        let mut written = |t: &str| {
            if let Ok(mut w) = job.written.lock() {
                *w = t.to_string();
            }
        };
        answer(by, &job.question, &job.passages, &mut written, &stop).map_err(|e| e.to_string())
    }

    /// What to ask, loaded if it is a built-in model.
    fn chat<'a>(
        &'a mut self,
        how: &'a Summarizer,
        data_dir: &std::path::Path,
        graphics: Graphics,
        stop: &dyn Fn() -> bool,
    ) -> Result<&'a dyn Chat, String> {
        match how {
            Summarizer::Server(settings) => Ok(settings),
            Summarizer::Off => Err("the model is off in Settings → Import".into()),
            Summarizer::Builtin(model) => self.builtin(*model, data_dir, graphics, stop),
        }
    }

    #[cfg(feature = "builtin-model")]
    fn builtin(
        &mut self,
        model: SummaryModel,
        data_dir: &std::path::Path,
        graphics: Graphics,
        stop: &dyn Fn() -> bool,
    ) -> Result<&dyn Chat, String> {
        if self.model.as_mut().is_none_or(|m| !m.is(model, graphics)) {
            // The old one goes first: two at once may not fit in memory.
            self.model = None;
            self.model = Some(
                blossom_semantic::LocalModel::load(model, data_dir, graphics, stop)
                    .map_err(|e| e.to_string())?,
            );
        }
        match &self.model {
            Some(m) => Ok(m),
            None => Err("no model".into()),
        }
    }

    #[cfg(not(feature = "builtin-model"))]
    #[allow(clippy::unused_self)] // the same shape as with built-in models
    fn builtin(
        &mut self,
        _: SummaryModel,
        _: &std::path::Path,
        _: Graphics,
        _: &dyn Fn() -> bool,
    ) -> Result<&dyn Chat, String> {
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
            graphics: Graphics::Auto,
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
        // An answer from the same loaded model (S35).
        let data_dir = PathBuf::from(std::env::var_os("BLOSSOM_SUMMARY_DATA").unwrap());
        let how = Summarizer::Builtin(blossom_semantic::SummaryModel::SmolLm3);
        let (written, got) = ask(&mut s, how, data_dir);
        let got = got.unwrap();
        println!("{got:?}");
        assert!(got.text.contains("14") && got.quote.is_some(), "{got:?}");
        assert_eq!(written, got.text);
    }

    /// Asks what the seeds cost.
    #[allow(clippy::unwrap_used)] // a test's helper
    fn ask(
        s: &mut Summaries,
        how: Summarizer,
        data_dir: PathBuf,
    ) -> (String, Result<Answer, String>) {
        let (done, answer) = oneshot::channel();
        let written = Arc::new(Mutex::new(String::new()));
        let passage = |text: &str| Passage {
            hit: blossom_semantic::Hit {
                index: 0,
                score: 0.9,
                part: 0,
            },
            text: text.into(),
        };
        s.answer(AnswerJob {
            how,
            data_dir,
            graphics: Graphics::Auto,
            question: "How much did the seeds cost?".into(),
            passages: vec![
                passage("Tea - kitchen.org\nGreen and black."),
                passage("Seed order - garden.org\nRunner beans and peas, EUR 14.50 in all."),
            ],
            written: written.clone(),
            cancel: Arc::new(AtomicBool::new(false)),
            done,
        });
        let got = iced::futures::executor::block_on(answer).unwrap();
        let written = written.lock().unwrap().clone();
        (written, got)
    }

    /// An answer through the thread, from a server that answers once.
    #[test]
    fn an_answer_through_the_thread() {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/v1", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            let (mut c, _) = listener.accept().unwrap();
            let mut got = String::new();
            let mut buf = [0; 4096];
            // The end of the request's JSON.
            while !got.trim_end().ends_with('}') {
                let n = c.read(&mut buf).unwrap();
                got.push_str(&String::from_utf8_lossy(&buf[..n]));
            }
            let said = "Quote: EUR 14.50 in all\\nNote: 2\\n\
                        Answers the question: yes\\nAnswer: They cost EUR 14.50.";
            let body = format!(
                "data: {{\"choices\":[{{\"delta\":{{\"content\":\"{said}\"}}}}]}}\n\n\
                 data: [DONE]\n\n"
            );
            write!(
                c,
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\
                 Content-Length: {}\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
        });
        let config = blossom_vault::config::ImportConfig {
            summary: Some("server".into()),
            server: Some(url),
            server_model: Some("m".into()),
            ..Default::default()
        };
        let how = Summarizer::from_config(&config, None).unwrap();
        let mut s = Summaries::default();
        let (written, got) = ask(&mut s, how, PathBuf::new());
        let got = got.unwrap();
        assert_eq!(got.text, "They cost EUR 14.50.");
        assert_eq!(got.quote.as_deref(), Some("EUR 14.50 in all"));
        assert_eq!((got.source, written), (Some(1), got.text));
        // Off: it says where to change that.
        let (_, off) = ask(&mut s, Summarizer::Off, PathBuf::new());
        assert!(off.unwrap_err().contains("Settings"));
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
            graphics: Graphics::Auto,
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
