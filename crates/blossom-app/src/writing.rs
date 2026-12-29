//! What a check found in the section being edited (S33), kept on its words
//! while the text changes.

use std::ops::Range;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use blossom_semantic::writing::{Finding, Kind, Part, Place};
use iced::widget::text_editor::Position;

/// A change of the text: these bytes were replaced by so many.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Change {
    old: Range<usize>,
    new: usize,
}

impl Change {
    /// The one change that makes `new` of `old`; `None` when they are the
    /// same.
    fn between(old: &str, new: &str) -> Option<Change> {
        if old == new {
            return None;
        }
        let start: usize = old
            .chars()
            .zip(new.chars())
            .take_while(|(a, b)| a == b)
            .map(|(c, _)| c.len_utf8())
            .sum();
        let end: usize = old[start..]
            .chars()
            .rev()
            .zip(new[start..].chars().rev())
            .take_while(|(a, b)| a == b)
            .map(|(c, _)| c.len_utf8())
            .sum();
        Some(Change {
            old: start..old.len() - end,
            new: new.len() - end - start,
        })
    }

    /// Where `at` is afterwards; `None` when its own words changed.
    fn moved(&self, at: &Range<usize>) -> Option<Range<usize>> {
        if at.end <= self.old.start {
            return Some(at.clone());
        }
        if at.start >= self.old.end {
            let to = |n: usize| n - self.old.len() + self.new;
            return Some(to(at.start)..to(at.end));
        }
        None
    }
}

/// Whether the word at `at` goes on beyond it.
fn goes_on(text: &str, at: &Range<usize>) -> (bool, bool) {
    let word = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
    (
        word(text[..at.start].chars().next_back()) && word(text[at.start..].chars().next()),
        word(text[at.end..].chars().next()) && word(text[..at.end].chars().next_back()),
    )
}

/// The byte `n` characters into `text`.
fn byte_of(text: &str, n: usize) -> Option<usize> {
    text.char_indices()
        .map(|(at, _)| at)
        .chain([text.len()])
        .nth(n)
}

/// The bytes of a place in `text`.
pub fn bytes_of(text: &str, place: &Place) -> Option<Range<usize>> {
    let (a, b) = (byte_of(text, place.start)?, byte_of(text, place.end)?);
    (a < b).then_some(a..b)
}

/// One finding in the list.
#[derive(Clone, Debug)]
pub struct Item {
    /// Tells it from the others.
    pub id: u64,
    /// What `OfflineGloss` said.
    pub finding: Finding,
    /// Its bytes in the text; `None` when it is about all of it.
    pub at: Option<Range<usize>>,
    /// Its words.
    pub words: String,
    /// Other wordings asked for, and what they replace.
    pub other: Option<(Range<usize>, Vec<String>)>,
}

/// A check under way.
#[derive(Debug)]
struct Job {
    id: u64,
    part: Part,
    cancel: Arc<AtomicBool>,
    /// The text it was given, where that starts, and the changes since.
    text: String,
    base: usize,
    changes: Vec<Change>,
    /// Findings have come already.
    heard: bool,
}

/// Other wordings being asked for.
#[derive(Debug)]
struct Asking {
    id: u64,
    item: u64,
    cancel: Arc<AtomicBool>,
    /// The paragraph sent, and where it starts.
    text: String,
    base: usize,
}

/// The findings of the open editor.
#[derive(Debug, Default)]
pub struct Writing {
    /// The list is shown.
    pub open: bool,
    /// The findings, in the text's order.
    pub items: Vec<Item>,
    /// What wasn't checked, and why.
    pub missing: Vec<String>,
    /// Some check has ended.
    pub checked: bool,
    /// The finding chosen.
    pub chosen: Option<u64>,
    /// The text the places are in.
    text: String,
    job: Option<Job>,
    asking: Option<Asking>,
}

impl Drop for Writing {
    fn drop(&mut self) {
        self.cancel();
        self.forget_wordings();
    }
}

/// A new number for a finding or a job.
fn number() -> u64 {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

impl Writing {
    /// Starts a check of `text[range]`: its number, the text to send and
    /// how to stop it. What the same checks found before goes.
    pub fn start(
        &mut self,
        text: &str,
        range: Range<usize>,
        part: Part,
    ) -> (u64, String, Arc<AtomicBool>) {
        self.cancel();
        self.sync(text);
        self.text = text.to_string();
        let grammar = part == Part::Grammar;
        self.items
            .retain(|i| (i.finding.kind() == Kind::Grammar) != grammar);
        self.missing.clear();
        self.open = true;
        self.checked = false;
        let job = Job {
            id: number(),
            part,
            cancel: Arc::default(),
            text: text[range.clone()].to_string(),
            base: range.start,
            changes: Vec::new(),
            heard: false,
        };
        let out = (job.id, job.text.clone(), Arc::clone(&job.cancel));
        self.job = Some(job);
        out
    }

    /// The number of the check under way.
    #[cfg(test)]
    pub fn job(&self) -> Option<u64> {
        self.job.as_ref().map(|j| j.id)
    }

    /// What is being checked now.
    pub fn running(&self) -> Option<Part> {
        self.job.as_ref().map(|j| j.part)
    }

    /// Stops the check under way.
    pub fn cancel(&mut self) {
        if let Some(j) = self.job.take() {
            j.cancel.store(true, Ordering::Relaxed);
        }
    }

    /// Findings of job `id` come in. Those whose words changed meanwhile
    /// are left out (R4).
    pub fn found(&mut self, id: u64, findings: Vec<Finding>) {
        let Some(job) = self.job.as_mut().filter(|j| j.id == id) else {
            return;
        };
        job.heard = true;
        for finding in findings {
            let at = match &finding.place {
                None => None,
                Some(p) => {
                    let place = bytes_of(&job.text, p)
                        .map(|r| r.start + job.base..r.end + job.base)
                        .and_then(|r| job.changes.iter().try_fold(r, |r, c| c.moved(&r)));
                    if place.is_none() {
                        continue;
                    }
                    place
                }
            };
            let words = at.clone().and_then(|r| self.text.get(r));
            self.items.push(Item {
                id: number(),
                words: words.unwrap_or_default().to_string(),
                finding,
                at,
                other: None,
            });
        }
        self.items
            .sort_by_key(|i| i.at.as_ref().map_or((usize::MAX, 0), |r| (r.start, r.end)));
    }

    /// Job `id` ended; whether it is the one under way. `all` are its
    /// findings, used when none came before the end.
    pub fn ended(&mut self, id: u64, all: Vec<Finding>, missing: Vec<String>) -> bool {
        let Some(job) = self.job.as_ref().filter(|j| j.id == id) else {
            return false;
        };
        if !job.heard {
            self.found(id, all);
        }
        self.job = None;
        self.missing = missing;
        self.checked = true;
        true
    }

    /// The text is `new` now: findings move with their words, and those
    /// whose words changed go (R4).
    pub fn sync(&mut self, new: &str) {
        if self.items.is_empty() && self.job.is_none() {
            return;
        }
        let Some(change) = Change::between(&self.text, new) else {
            return;
        };
        let old = std::mem::replace(&mut self.text, new.to_string());
        let keep = |at: &Range<usize>| {
            let to = change.moved(at)?;
            // Letters typed onto a word make another word of it.
            let ((a, b), (c, d)) = (goes_on(&old, at), goes_on(new, &to));
            ((!c || a) && (!d || b)).then_some(to)
        };
        self.items.retain_mut(|i| {
            if let Some(at) = &i.at {
                let Some(to) = keep(at) else { return false };
                i.at = Some(to);
            }
            i.other = i.other.take().and_then(|(at, all)| Some((keep(&at)?, all)));
            true
        });
        if let Some(j) = &mut self.job {
            j.changes.push(change);
        }
    }

    /// The finding `id`.
    pub fn item(&self, id: u64) -> Option<&Item> {
        self.items.iter().find(|i| i.id == id)
    }

    /// Hides `id` until the next check (R5).
    pub fn ignore(&mut self, id: u64) {
        self.items.retain(|i| i.id != id);
    }

    /// `word` is known now: it isn't reported any more.
    pub fn known(&mut self, word: &str) {
        self.items
            .retain(|i| i.finding.kind() != Kind::Spelling || i.words != word);
    }

    /// Asks for other wordings of `id`: a number, the paragraph around its
    /// words, their place in it, and how to stop.
    pub fn ask(&mut self, id: u64) -> Option<(u64, String, Place, Arc<AtomicBool>)> {
        self.forget_wordings();
        let at = self.item(id)?.at.clone()?;
        let base = self.text[..at.start].rfind("\n\n").map_or(0, |n| n + 2);
        let end = self.text[at.end..]
            .find("\n\n")
            .map_or(self.text.len(), |n| at.end + n);
        let text = self.text[base..end].to_string();
        let count = |to: usize| self.text[base..to].chars().count();
        let place = Place {
            start: count(at.start),
            end: count(at.end),
        };
        let asking = Asking {
            id: number(),
            item: id,
            cancel: Arc::default(),
            text: text.clone(),
            base,
        };
        let out = (asking.id, text, place, Arc::clone(&asking.cancel));
        self.asking = Some(asking);
        Some(out)
    }

    /// The finding other wordings are being asked for.
    pub fn asking(&self) -> Option<u64> {
        self.asking.as_ref().map(|a| a.item)
    }

    fn forget_wordings(&mut self) {
        if let Some(a) = self.asking.take() {
            a.cancel.store(true, Ordering::Relaxed);
        }
    }

    /// The other wordings asked for as `id` came.
    ///
    /// # Errors
    ///
    /// Why they can't be used.
    pub fn worded(&mut self, id: u64, place: &Place, all: Vec<String>) -> Result<(), String> {
        let Some(asked) = self.asking.take_if(|a| a.id == id) else {
            return Ok(());
        };
        if all.is_empty() {
            return Err("There is no better wording".into());
        }
        let there = self
            .text
            .get(asked.base..)
            .is_some_and(|t| t.starts_with(&asked.text));
        let at = bytes_of(&asked.text, place).filter(|_| there);
        let at = at.ok_or("The text has changed; ask again")?;
        let at = at.start + asked.base..at.end + asked.base;
        if let Some(i) = self.items.iter_mut().find(|i| i.id == asked.item) {
            i.other = Some((at, all));
        }
        Ok(())
    }

    /// The wordings asked for as `id` didn't come; whether they were
    /// still wanted.
    pub fn not_worded(&mut self, id: u64) -> bool {
        self.asking.take_if(|a| a.id == id).is_some()
    }

    /// The words at `at`.
    pub fn words(&self, at: &Range<usize>) -> &str {
        self.text.get(at.clone()).unwrap_or_default()
    }

    /// The marks for the editor: line, bytes in it and kind. Style first,
    /// so that a misspelled word shows in a badly built sentence.
    pub fn marks(&self) -> Vec<(usize, Range<usize>, Kind)> {
        let mut out = Vec::new();
        for kind in [Kind::Style, Kind::Grammar, Kind::Spelling] {
            for i in self.items.iter().filter(|i| i.finding.kind() == kind) {
                let Some(at) = &i.at else { continue };
                let first = position(&self.text, at.start);
                for (n, part) in self.words(at).split('\n').enumerate() {
                    let column = if n == 0 { first.column } else { 0 };
                    let long = part.trim_end_matches('\r').len();
                    if long > 0 {
                        out.push((first.line + n, column..column + long, kind));
                    }
                }
            }
        }
        out
    }
}

/// Where byte `at` of `text` is in an editor.
pub fn position(text: &str, at: usize) -> Position {
    let before = &text[..at];
    let start = before.rfind('\n').map_or(0, |n| n + 1);
    Position {
        line: before.matches('\n').count(),
        column: at - start,
    }
}

/// The byte of `text` at `position`.
pub fn offset(text: &str, p: Position) -> usize {
    let line = text
        .split_inclusive('\n')
        .take(p.line)
        .map(str::len)
        .sum::<usize>();
    (line + p.column).min(text.len())
}

/// What differs between two versions of a sentence: the start they share,
/// each one's own middle, and the end they share. Whole words.
pub fn difference<'a>(old: &'a str, new: &'a str) -> (&'a str, &'a str, &'a str, &'a str) {
    let Some(c) = Change::between(old, new) else {
        return (old, "", "", "");
    };
    // Back to the start of the word, on to its end.
    let word = |c: char| c.is_alphanumeric() && !crate::cjk::is_cjk(c);
    let start = old[..c.old.start].trim_end_matches(word).len();
    let tail = old[c.old.end..].trim_start_matches(word).len();
    (
        &old[..start],
        &old[start..old.len() - tail],
        &new[start..new.len() - tail],
        &old[old.len() - tail..],
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn finding(category: &str, start: usize, end: usize) -> Finding {
        Finding {
            category: category.into(),
            place: Some(Place { start, end }),
            reason: String::new(),
            suggestions: Vec::new(),
        }
    }

    fn words(w: &Writing) -> Vec<&str> {
        for i in &w.items {
            assert_eq!(i.at.clone().map_or("", |r| w.words(&r)), i.words);
        }
        w.items.iter().map(|i| i.words.as_str()).collect()
    }

    #[test]
    fn findings_stay_on_their_words() {
        // S33 R4. Places are characters, not bytes.
        let mut w = Writing::default();
        let text = "Über teh 你好 wrod end";
        let (id, sent, _) = w.start(text, 0..text.len(), Part::Instant);
        assert_eq!(sent, text);
        w.found(
            id,
            vec![finding("spelling", 12, 16), finding("spelling", 5, 8)],
        );
        assert_eq!(words(&w), ["teh", "wrod"]);
        assert!(w.ended(id, Vec::new(), Vec::new()));
        w.sync("Well, Über teh 你好 wrod end");
        assert_eq!(words(&w), ["teh", "wrod"]);
        // Letters typed onto the word make it another one.
        w.sync("Well, Über tehs 你好 wrod end");
        assert_eq!(words(&w), ["wrod"]);
        w.sync("Well, Über tehs 你好 wrod, end");
        assert_eq!(words(&w), ["wrod"]);
        w.sync("Well, Über tehs 你好 wod, end");
        assert_eq!(words(&w), [""; 0]);
    }

    #[test]
    fn findings_come_to_a_text_that_changed_meanwhile() {
        // S33 R2, R4: only the second part is checked, while typing.
        let mut w = Writing::default();
        let text = "One.\nHe are. She are.";
        let (id, sent, cancel) = w.start(text, 5..text.len(), Part::Grammar);
        assert_eq!(sent, "He are. She are.");
        w.sync("One!!\nHe are. She are.");
        w.sync("One!!\nHe is. She are.");
        w.found(
            id,
            vec![finding("grammar", 0, 7), finding("grammar", 8, 16)],
        );
        assert_eq!(words(&w), ["She are."]);
        // Another check's answer changes nothing.
        w.found(id + 1000, vec![finding("grammar", 0, 2)]);
        assert!(!w.ended(id + 1000, Vec::new(), Vec::new()));
        assert_eq!(w.items.len(), 1);
        // A style check keeps the grammar findings.
        let (style, ..) = w.start("One!!\nHe is. She are.", 0..21, Part::Instant);
        assert!(cancel.load(Ordering::Relaxed));
        // Its findings only at the end.
        w.ended(style, vec![finding("vague", 0, 3)], vec!["x".into()]);
        assert_eq!(words(&w), ["One", "She are."]);
        assert_eq!((w.missing.len(), w.checked), (1, true));
        drop(w);
    }

    #[test]
    fn marks_are_per_line() {
        // S33 R3.
        let mut w = Writing::default();
        let text = "a bcd\r\nef gh\nend";
        let (id, ..) = w.start(text, 0..text.len(), Part::Instant);
        w.found(id, vec![finding("spelling", 2, 5), finding("odd", 2, 9)]);
        assert_eq!(
            w.marks(),
            [
                (0, 2..5, Kind::Style),
                (1, 0..2, Kind::Style),
                (0, 2..5, Kind::Spelling)
            ]
        );
        for at in [0, 3, 7, 9, 13, 16] {
            assert_eq!(offset(text, position(text, at)), at);
        }
    }

    #[test]
    fn other_wordings_belong_to_their_paragraph() {
        // S33 R5.
        let mut w = Writing::default();
        let text = "Ä first.\n\nWe utilize it. Fine.\n\nLast.";
        let (id, ..) = w.start(text, 0..text.len(), Part::Instant);
        w.found(id, vec![finding("simpler_word", 13, 20)]);
        w.ended(id, Vec::new(), Vec::new());
        let item = w.items[0].id;
        let (ask, sent, place, _) = w.ask(item).unwrap();
        assert_eq!(sent, "We utilize it. Fine.");
        assert_eq!(place, Place { start: 3, end: 10 });
        assert_eq!(w.asking(), Some(item));
        let sentence = Place { start: 0, end: 14 };
        w.worded(ask, &sentence, vec!["We use it.".into()]).unwrap();
        let (at, all) = w.items[0].other.clone().unwrap();
        assert_eq!((w.words(&at), all.len()), ("We utilize it.", 1));
        // Changed words in the sentence: the wordings go, the finding stays.
        w.sync("Ä first.\n\nWe utilize that. Fine.\n\nLast.");
        assert!(w.items[0].other.is_none());
        // The paragraph changed while waiting.
        let (ask, _, place, _) = w.ask(item).unwrap();
        w.sync("Ä first.\n\nYes, we utilize that. Fine.\n\nLast.");
        assert!(w.worded(ask, &place, vec!["x".into()]).is_err());
        w.known("utilize");
        assert_eq!(w.items.len(), 1, "only spelling");
        w.ignore(item);
        assert!(w.items.is_empty());
    }

    #[test]
    fn the_changed_words_of_a_sentence() {
        assert_eq!(
            difference("She have waited.", "She has waited."),
            ("She ", "have", "has", " waited.")
        );
        assert_eq!(
            difference("Он сказал", "Он сказал."),
            ("Он ", "сказал", "сказал.", "")
        );
        assert_eq!(difference("a", "a"), ("a", "", "", ""));
        assert_eq!(
            difference("我去学校", "我去了学校"),
            ("我去", "", "了", "学校")
        );
    }
}
