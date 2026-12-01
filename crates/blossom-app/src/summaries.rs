//! Summaries of imported files, in the background (S20 R11): a thread of
//! its own that keeps the summary model loaded between imports and lets
//! it go after [`IDLE`], so its memory comes back.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::time::Duration;

use blossom_semantic::{Summarizer, Summary};
use iced::futures::channel::oneshot;

/// How long an unused model stays loaded.
const IDLE: Duration = Duration::from_mins(5);

/// One summary to write.
pub struct Job {
    /// What writes it: a built-in model or a server (never Off).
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
    /// Set when the entry is saved or discarded.
    pub cancel: Arc<AtomicBool>,
    /// Where the summary, or why there is none, goes.
    pub done: oneshot::Sender<Result<Summary, String>>,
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
    fn run(&mut self, job: &Job) -> Result<Summary, String> {
        let stop = || job.cancel.load(Ordering::Relaxed);
        if stop() {
            return Err("stopped".into());
        }
        match &job.how {
            Summarizer::Server(settings) => {
                blossom_semantic::summarise_with_server(settings, &job.title, &job.text, &job.tags)
                    .map_err(|e| e.to_string())
            }
            Summarizer::Off => Err("summaries are off".into()),
            Summarizer::Builtin(model) => self.builtin(*model, job, &stop),
        }
    }

    #[cfg(feature = "builtin-model")]
    fn builtin(
        &mut self,
        model: blossom_semantic::SummaryModel,
        job: &Job,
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
        m.summarise(&job.title, &job.text, &job.tags, stop)
            .map_err(|e| e.to_string())
    }

    #[cfg(not(feature = "builtin-model"))]
    #[allow(clippy::unused_self)] // the same shape as with built-in models
    fn builtin(
        &mut self,
        _: blossom_semantic::SummaryModel,
        _: &Job,
        _: &dyn Fn() -> bool,
    ) -> Result<Summary, String> {
        Err("this build has no built-in models; choose a server in Settings → Import".into())
    }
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
            cancel: Arc::new(AtomicBool::new(false)),
            done,
        });
        let summary = iced::futures::executor::block_on(answer).unwrap().unwrap();
        println!("{summary:?}");
        assert!(summary.text.to_lowercase().contains("seed"), "{summary:?}");
        assert_ne!(summary.tags, Vec::<String>::new());
    }
}
