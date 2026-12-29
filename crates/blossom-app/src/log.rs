//! The message line and the message log (spec S12). Every message the app
//! has for the user goes into the log, which lives as long as the app
//! runs. The line at the bottom of the window shows the newest one until
//! it fades; one that can be undone keeps an Undo button there until a
//! newer message takes its place. Nothing pops up and nothing needs
//! dismissing.

use std::collections::VecDeque;
use std::fmt::Write as _;
use std::time::{Duration, Instant};

use blossom_vault::ops::Change;

/// The most entries kept; the oldest go first.
pub const LIMIT: usize = 5000;

/// How long a message stays on the line.
const FADE: Duration = Duration::from_secs(8);

/// How long an error or a warning stays on the line.
const FADE_PROBLEM: Duration = Duration::from_secs(30);

/// What a message is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Something happened.
    Info,
    /// Something the user asked for finished.
    Done,
    /// Something to look at, nothing lost.
    Warning,
    /// Something failed.
    Error,
}

impl Kind {
    /// The kind a message reads as: failures are errors, refusals and
    /// cautions warnings, the rest information. Callers that know better
    /// say so with [`Log::push`].
    #[must_use]
    pub fn of(text: &str) -> Kind {
        let t = text.to_lowercase();
        let starts = |p: &str| t.starts_with(p);
        if starts("couldn't") || starts("can't") || t.contains("failed") || t.contains("error") {
            Kind::Error
        } else if t.contains("conflict")
            || t.contains("isn't")
            || t.contains("not supported")
            || t.contains("was deleted")
            || starts("no ")
            || starts("nothing ")
            || starts("press ")
            || t.contains("settings: ")
        {
            Kind::Warning
        } else {
            Kind::Info
        }
    }

    /// A one-character mark, so the kind shows without colour.
    #[must_use]
    pub fn mark(self) -> &'static str {
        match self {
            Kind::Info => "·",
            Kind::Done => "✓",
            Kind::Warning => "!",
            Kind::Error => "✕",
        }
    }

    fn word(self) -> &'static str {
        match self {
            Kind::Info => "info",
            Kind::Done => "done",
            Kind::Warning => "warning",
            Kind::Error => "error",
        }
    }
}

/// One message.
#[derive(Clone, Debug)]
pub struct Entry {
    /// Wall-clock time, for the log.
    pub time: chrono::NaiveTime,
    /// When it was said, for fading.
    pub at: Instant,
    /// What it is about.
    pub kind: Kind,
    /// The text.
    pub text: String,
    /// The same text came this many times in a row (S12 R12).
    pub count: u32,
}

/// The log, the line and the one operation that can be undone.
pub struct Log {
    entries: VecDeque<Entry>,
    /// Number of entries ever pushed, so the line can tell whether the
    /// undoable entry is still the newest.
    pushed: u64,
    /// The undoable operation: the `pushed` number of its entry, and the
    /// changes that undo it.
    undo: Option<(u64, Vec<Change>)>,
    /// A file the newest message is about, for Show in folder (S32 R6).
    made: Option<(u64, std::path::PathBuf)>,
    /// The line was cleared (a new folder opened); older entries stay in
    /// the log but not on the line.
    cleared: u64,
    /// The log panel is open.
    pub open: bool,
    /// The panel's height in logical pixels.
    pub height: f32,
    /// Only entries whose text or kind contains this (any case) are shown.
    pub filter: String,
}

/// The log panel's height until the user drags it.
pub const HEIGHT: f32 = 220.0;

/// The panel's height limits.
pub const MIN_HEIGHT: f32 = 80.0;
/// See [`MIN_HEIGHT`].
pub const MAX_HEIGHT: f32 = 900.0;

impl Default for Log {
    fn default() -> Log {
        Log {
            entries: VecDeque::new(),
            pushed: 0,
            undo: None,
            made: None,
            cleared: 0,
            open: false,
            height: HEIGHT,
            filter: String::new(),
        }
    }
}

impl Log {
    /// Adds a message of `kind`.
    pub fn push(&mut self, kind: Kind, text: impl Into<String>, now: Instant) {
        let text = text.into();
        let time = chrono::Local::now().time();
        if let Some(last) = self.entries.back_mut()
            && last.text == text
            && last.kind == kind
        {
            // Folded: a burst of the same message is one line (R12).
            last.count += 1;
            last.at = now;
            last.time = time;
            self.pushed += 1;
            return;
        }
        self.entries.push_back(Entry {
            time,
            at: now,
            kind,
            text,
            count: 1,
        });
        self.pushed += 1;
        while self.entries.len() > LIMIT {
            self.entries.pop_front();
        }
    }

    /// Adds a message whose kind is read from its text ([`Kind::of`]).
    pub fn say(&mut self, text: impl Into<String>, now: Instant) {
        let text = text.into();
        let kind = Kind::of(&text);
        self.push(kind, text, now);
    }

    /// Adds a finished operation that `changes` undo (S12 R2).
    pub fn say_undo(&mut self, text: impl Into<String>, changes: Vec<Change>, now: Instant) {
        self.push(Kind::Done, text, now);
        self.undo = (!changes.is_empty()).then_some((self.pushed, changes));
    }

    /// Takes the undoable operation, if its message is still the newest.
    pub fn take_undo(&mut self) -> Option<Vec<Change>> {
        match self.undo.take() {
            Some((n, changes)) if n == self.pushed => Some(changes),
            _ => None,
        }
    }

    /// The newest message says where `file` went: the line offers its
    /// folder (S32 R6).
    pub fn offer_folder(&mut self, file: std::path::PathBuf) {
        self.made = Some((self.pushed, file));
    }

    /// The file whose folder the line offers.
    #[must_use]
    pub fn made(&self) -> Option<&std::path::Path> {
        let (n, file) = self.made.as_ref()?;
        (*n == self.pushed).then_some(file)
    }

    /// Whether the line offers Undo.
    #[must_use]
    pub fn can_undo(&self) -> bool {
        self.undo.as_ref().is_some_and(|(n, _)| *n == self.pushed)
    }

    /// Empties the line and forgets the undo, keeping the log (a new
    /// folder was opened).
    pub fn clear_line(&mut self) {
        self.cleared = self.pushed;
        self.undo = None;
        self.made = None;
    }

    /// The entry the line shows at `now`: the newest, until it fades. An
    /// undoable one, or one with a file to show, stays until a newer message
    /// comes (R3).
    #[must_use]
    pub fn line(&self, now: Instant) -> Option<&Entry> {
        if self.pushed == self.cleared {
            return None;
        }
        let last = self.entries.back()?;
        let fade = match last.kind {
            _ if self.can_undo() || self.made().is_some() => return Some(last),
            Kind::Error | Kind::Warning => FADE_PROBLEM,
            Kind::Info | Kind::Done => FADE,
        };
        (now.duration_since(last.at) < fade).then_some(last)
    }

    /// Whether the line will change by itself later (so the app keeps a
    /// clock running).
    #[must_use]
    pub fn fading(&self, now: Instant) -> bool {
        self.line(now).is_some() && !self.can_undo() && self.made().is_none()
    }

    /// The newest message's text, whether or not it is on the line.
    #[must_use]
    pub fn last_text(&self) -> Option<&str> {
        if self.pushed == self.cleared {
            return None;
        }
        self.entries.back().map(|e| e.text.as_str())
    }

    /// All entries, oldest first.
    #[cfg(test)]
    pub fn entries(&self) -> impl Iterator<Item = &Entry> {
        self.entries.iter()
    }

    /// Forgets every entry.
    pub fn clear(&mut self) {
        self.entries.clear();
        self.clear_line();
    }

    /// The log as text, one line per entry (`14:03:27 error  Couldn't …`),
    /// for copying and saving (R6).
    #[must_use]
    pub fn text(&self) -> String {
        self.text_matching("")
    }

    /// The entries matching [`Log::filter`] as text, for the panel (R11).
    #[must_use]
    pub fn shown(&self) -> String {
        self.text_matching(&self.filter)
    }

    fn text_matching(&self, filter: &str) -> String {
        let filter = filter.trim().to_lowercase();
        let mut out = String::new();
        for e in &self.entries {
            if !filter.is_empty()
                && !e.text.to_lowercase().contains(&filter)
                && e.kind.word() != filter
            {
                continue;
            }
            let _ = write!(
                out,
                "{}  {:<7}  {}",
                e.time.format("%H:%M:%S"),
                e.kind.word(),
                e.text
            );
            if e.count > 1 {
                let _ = write!(out, " (×{})", e.count);
            }
            out.push('\n');
        }
        out
    }
}

/// Ticks once a second while subscribed: the app subscribes only while
/// the line will fade, so it redraws when it does.
pub fn ticker() -> iced::Subscription<()> {
    iced::Subscription::run(tick_stream)
}

/// Ticks once a minute, always: the app checks whether the date changed
/// (S22 R1).
pub fn minute_ticker() -> iced::Subscription<()> {
    iced::Subscription::run(minute_stream)
}

fn tick_stream() -> impl iced::futures::Stream<Item = ()> {
    ticks(Duration::from_secs(1))
}

fn minute_stream() -> impl iced::futures::Stream<Item = ()> {
    ticks(Duration::from_secs(60))
}

/// A `()` every `period`.
fn ticks(period: Duration) -> impl iced::futures::Stream<Item = ()> {
    use iced::futures::{SinkExt as _, StreamExt as _};
    iced::stream::channel(
        1,
        async move |mut out: iced::futures::channel::mpsc::Sender<()>| {
            let (tx, mut rx) = iced::futures::channel::mpsc::unbounded();
            // A thread, as the app's executor has no timer; it ends when the
            // subscription is dropped and the send fails.
            std::thread::spawn(move || {
                loop {
                    std::thread::sleep(period);
                    if tx.unbounded_send(()).is_err() {
                        break;
                    }
                }
            });
            while rx.next().await.is_some() {
                if out.send(()).await.is_err() {
                    break;
                }
            }
        },
    )
}

/// `blossom-log-20261127-140327.txt`, the name "Save…" suggests.
#[must_use]
pub fn file_name(now: chrono::NaiveDateTime) -> String {
    format!("blossom-log-{}.txt", now.format("%Y%m%d-%H%M%S"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn change() -> Change {
        Change {
            path: "a.org".into(),
            before: None,
            after: String::new(),
            removed: false,
        }
    }

    #[test]
    fn kinds_read_from_the_text() {
        assert_eq!(
            Kind::of("Couldn't save the setting: disk full"),
            Kind::Error
        );
        assert_eq!(Kind::of("Nothing to capture"), Kind::Warning);
        assert_eq!(
            Kind::of("a.org has edits that conflict with the disk version"),
            Kind::Warning
        );
        assert_eq!(Kind::of("Saved a.org"), Kind::Info);
    }

    #[test]
    fn the_line_fades_but_undo_stays_until_a_newer_message() {
        // S12 R2, R3.
        let t0 = Instant::now();
        let mut log = Log::default();
        assert!(log.line(t0).is_none());
        log.say("Saved a.org", t0);
        assert!(log.line(t0 + Duration::from_secs(7)).is_some());
        assert!(log.line(t0 + Duration::from_secs(9)).is_none());
        log.say("Couldn't read b.org", t0);
        assert!(log.line(t0 + Duration::from_secs(29)).is_some());
        log.say_undo("Moved to b.org", vec![change()], t0);
        assert!(log.can_undo());
        assert!(log.line(t0 + Duration::from_secs(3600)).is_some());
        log.say("Saved a.org", t0);
        assert!(!log.can_undo());
        assert!(log.take_undo().is_none());
        log.say_undo("Archived x", vec![change()], t0);
        assert!(log.take_undo().is_some());
        assert!(!log.can_undo());
        // A new folder: the line is empty, the log keeps everything.
        log.clear_line();
        assert!(log.line(t0).is_none());
        assert_eq!(log.entries().count(), 5);
    }

    #[test]
    fn filters_by_text_or_kind() {
        // S12 R11.
        let t0 = Instant::now();
        let mut log = Log::default();
        log.say("Saved a.org", t0);
        log.say("Couldn't read b.org", t0);
        log.filter = "B.ORG".into();
        assert_eq!(log.shown().lines().count(), 1);
        log.filter = "error".into();
        assert!(log.shown().contains("Couldn't read"));
        assert_eq!(log.shown().lines().count(), 1);
        log.filter = String::new();
        assert_eq!(log.shown().lines().count(), 2);
    }

    #[test]
    fn folds_repeats_keeps_a_limit_and_writes_text() {
        // S12 R4, R6, R12.
        let t0 = Instant::now();
        let mut log = Log::default();
        log.say("Saved a.org", t0);
        log.say("Saved a.org", t0);
        assert_eq!(log.entries().count(), 1);
        assert!(log.text().contains("Saved a.org (×2)"));
        for i in 0..LIMIT + 10 {
            log.say(format!("m{i}"), t0);
        }
        assert_eq!(log.entries().count(), LIMIT);
        assert_eq!(log.text().lines().count(), LIMIT);
        assert!(log.text().ends_with(&format!("m{}\n", LIMIT + 9)));
        assert_eq!(
            file_name(
                chrono::NaiveDate::from_ymd_opt(2026, 11, 27)
                    .unwrap()
                    .and_hms_opt(14, 3, 27)
                    .unwrap()
            ),
            "blossom-log-20261127-140327.txt"
        );
    }
}
