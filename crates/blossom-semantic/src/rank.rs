//! Which notes are worth showing for a search by meaning, and in which
//! order (S34 R2, R3).
//!
//! Embedding models score any two texts as somewhat alike: with
//! `multilingual-e5-base` every note of a folder scored between 0.72 and
//! 0.80 for a question none of them answers. So a score says little by
//! itself; what counts is how far it stands out from the other notes'. The
//! words of the query help: a note saying "crosswalk" is about it.

use std::collections::HashSet;

use blossom_index::Note;

use crate::Hit;
use crate::parts::{bodies, whole};

/// How many standard deviations above the average score the best of `n`
/// notes must be, or nothing is close in meaning. The more notes, the
/// further out the best is by chance alone. Measured, see S34.
fn best_stands_out(n: f32) -> f32 {
    (0.65 + 0.45 * n.ln()).min(2.5)
}

/// The others must reach this share of the best one's distance …
const NEAR_BEST: f32 = 0.6;

/// … and be at least this far above the average.
const STANDS_OUT: f32 = 1.0;

/// Below this many scored parts the best can't stand out by much;
/// [`STANDS_OUT`] alone decides.
const FEW: usize = 8;

/// Below this many there is no telling close from far: all are kept.
const TOO_FEW: usize = 4;

/// What holding all the words that tell is worth beside the meaning, in
/// standard deviations.
const WORDS_WORTH: f32 = 2.0;

/// Words that make a question rather than say what it is about. Only for
/// the languages people wrote them in so far; elsewhere a common word
/// counts little anyway, by its weight.
const FILLER: &[&str] = &[
    // English
    "a",
    "about",
    "all",
    "am",
    "an",
    "and",
    "any",
    "are",
    "as",
    "at",
    "be",
    "been",
    "by",
    "can",
    "could",
    "did",
    "do",
    "does",
    "done",
    "email",
    "emails",
    "find",
    "for",
    "from",
    "get",
    "give",
    "had",
    "has",
    "have",
    "how",
    "i",
    "in",
    "is",
    "it",
    "its",
    "left",
    "list",
    "me",
    "my",
    "need",
    "note",
    "notes",
    "of",
    "on",
    "or",
    "our",
    "remaining",
    "should",
    "show",
    "so",
    "still",
    "such",
    "task",
    "tasks",
    "tell",
    "that",
    "the",
    "their",
    "them",
    "there",
    "these",
    "they",
    "this",
    "those",
    "to",
    "todo",
    "us",
    "was",
    "we",
    "were",
    "what",
    "what's",
    "when",
    "where",
    "which",
    "who",
    "why",
    "will",
    "with",
    "would",
    "you",
    "your",
    // Russian
    "а",
    "был",
    "была",
    "были",
    "было",
    "в",
    "все",
    "где",
    "для",
    "до",
    "его",
    "ее",
    "есть",
    "еще",
    "и",
    "из",
    "или",
    "их",
    "к",
    "как",
    "какая",
    "какие",
    "какой",
    "когда",
    "кто",
    "ли",
    "мне",
    "мы",
    "на",
    "надо",
    "найди",
    "найти",
    "не",
    "нужно",
    "о",
    "об",
    "от",
    "осталось",
    "по",
    "покажи",
    "почему",
    "при",
    "про",
    "с",
    "со",
    "так",
    "то",
    "у",
    "что",
    "это",
    "я",
    "задача",
    "задаче",
    "задачи",
    "задачу",
    // German, French, Spanish
    "auf",
    "das",
    "der",
    "die",
    "ein",
    "eine",
    "für",
    "ich",
    "im",
    "ist",
    "mit",
    "noch",
    "und",
    "von",
    "was",
    "wie",
    "wo",
    "wir",
    "zu",
    "dans",
    "de",
    "des",
    "du",
    "est",
    "et",
    "la",
    "le",
    "les",
    "où",
    "pour",
    "que",
    "quel",
    "quelle",
    "qui",
    "sur",
    "un",
    "une",
    "con",
    "cuál",
    "cómo",
    "dónde",
    "el",
    "en",
    "es",
    "los",
    "para",
    "por",
    "qué",
    "una",
    "y",
];

/// Chinese and Japanese are written without spaces, so their words are
/// looked for anywhere in the text.
fn unspaced(word: &str) -> bool {
    word.chars()
        .any(|c| matches!(c, '\u{3040}'..='\u{30ff}' | '\u{3400}'..='\u{9fff}'))
}

/// The words of `text`, in lower case.
pub(crate) fn words(text: &str) -> impl Iterator<Item = String> + '_ {
    text.split(|c: char| !(c.is_alphanumeric() || "'’_-".contains(c)))
        .map(|w| {
            w.trim_matches(|c: char| !c.is_alphanumeric())
                .replace('’', "'")
                .to_lowercase()
        })
        .filter(|w| !w.is_empty())
}

/// The words of `query` that say what it is about, each once; all of them
/// when it has no others.
fn telling(query: &str) -> Vec<String> {
    let mut seen = HashSet::new();
    let all: Vec<String> = words(query).filter(|w| seen.insert(w.clone())).collect();
    let tell = subject(query);
    if tell.is_empty() { all } else { tell }
}

/// The words of `query` that say what it is about, each once; may be none.
pub(crate) fn subject(query: &str) -> Vec<String> {
    let mut seen = HashSet::new();
    words(query)
        .filter(|w| !FILLER.contains(&w.as_str()) && (w.chars().count() > 1 || unspaced(w)))
        .filter(|w| seen.insert(w.clone()))
        .collect()
}

/// Whether `text` holds every one of `tell`.
pub(crate) fn holds_all(text: &str, tell: &[String]) -> bool {
    held_in(text, tell).iter().all(|h| *h)
}

/// Whether two words are one but for the ending (column, columns), or
/// `word` is part of a longer one (`diagram` in `subdiagram`).
fn same_word(word: &str, other: &str) -> bool {
    if word == other {
        return true;
    }
    let length = word.chars().count();
    if length < 4 {
        return false;
    }
    if other.contains(word) {
        return true;
    }
    let common = word
        .chars()
        .zip(other.chars())
        .take_while(|(a, b)| a == b)
        .count();
    common >= 4 && length - common <= 2 && other.chars().count() - common <= 2
}

/// For each of `tell`, whether the note holds it.
fn held(note: &Note, tell: &[String]) -> Vec<bool> {
    held_in(&whole(note), tell)
}

/// For each of `tell`, whether `text` holds it.
fn held_in(text: &str, tell: &[String]) -> Vec<bool> {
    let own: HashSet<String> = words(text).collect();
    let lower = text.to_lowercase();
    tell.iter()
        .map(|w| {
            if unspaced(w) {
                lower.contains(w.as_str())
            } else {
                own.contains(w) || own.iter().any(|o| same_word(w, o))
            }
        })
        .collect()
}

/// The words of `query` that tell what it is about and that none of
/// `notes` has (S34 R4), as typed but in lower case.
#[must_use]
pub fn absent_words(query: &str, notes: &[Note]) -> Vec<String> {
    let mut tell = telling(query);
    // A phrase in a language without spaces isn't a word to miss.
    tell.retain(|w| !unspaced(w) && !FILLER.contains(&w.as_str()));
    for n in notes {
        if tell.is_empty() {
            break;
        }
        let mut has = held(n, &tell).into_iter();
        tell.retain(|_| !has.next().unwrap_or(false));
    }
    tell
}

/// `found` (parts and their texts) ordered by closeness and by how many of
/// the query's telling words they hold, rare words counting more.
#[allow(clippy::cast_precision_loss)] // counts of parts
pub(crate) fn closest_parts<'a>(found: &[(Hit, &'a str)], query: &str) -> Vec<(Hit, &'a str)> {
    let scores: Vec<f32> = found.iter().map(|(h, _)| h.score).collect();
    let Spread { mean, sd, .. } = Spread::of(&scores);
    let tell = telling(query);
    let holds: Vec<Vec<bool>> = found.iter().map(|(_, t)| held_in(t, &tell)).collect();
    let weights: Vec<f32> = (0..tell.len())
        .map(|w| match holds.iter().filter(|h| h[w]).count() {
            0 => 0.0,
            having => (1.0 + found.len() as f32 / having as f32).ln(),
        })
        .collect();
    let all: f32 = weights.iter().sum();
    let mut ranked: Vec<(f32, (Hit, &str))> = found
        .iter()
        .zip(&holds)
        .map(|(f, holds)| {
            let own: f32 = holds
                .iter()
                .zip(&weights)
                .filter(|(has, _)| **has)
                .map(|(_, w)| w)
                .sum();
            let coverage = if all > 0.0 { own / all } else { 0.0 };
            let z = (f.0.score - mean) / sd.max(f32::EPSILON);
            (z + WORDS_WORTH * coverage, *f)
        })
        .collect();
    ranked.sort_by(|a, b| b.0.total_cmp(&a.0));
    ranked.into_iter().map(|(_, f)| f).collect()
}

/// The line of the note's part `part` that says most about `query`: the
/// one with most of the words that tell, else the first (S35 R1c). Empty
/// for a note that is only its title.
#[must_use]
pub fn matching_lines(note: &Note, part: usize, query: &str) -> String {
    let bodies = bodies(note);
    let Some(body) = bodies.get(part) else {
        return String::new();
    };
    let tell = telling(query);
    let mut best = ("", 0);
    for line in body.lines() {
        let n = held_in(line, &tell).iter().filter(|h| **h).count();
        if best.0.is_empty() || n > best.1 {
            best = (line, n);
        }
    }
    best.0.to_string()
}

/// How the scores of everything searched are spread, to tell what stands
/// out from it.
#[derive(Clone, Copy, Debug)]
pub struct Spread {
    count: usize,
    mean: f32,
    sd: f32,
}

impl Spread {
    /// The spread of `scores`.
    #[must_use]
    #[allow(clippy::cast_precision_loss)] // counts of parts
    pub fn of(scores: &[f32]) -> Spread {
        let n = scores.len().max(1) as f32;
        let mean = scores.iter().sum::<f32>() / n;
        let sd = (scores.iter().map(|s| (s - mean).powi(2)).sum::<f32>() / n).sqrt();
        Spread {
            count: scores.len(),
            mean,
            sd,
        }
    }
}

/// The hits worth showing, from `hits` of `notes` sorted best first: those
/// holding every word that tells, then the others by meaning and words
/// together. Empty when nothing stands out and no note has the words.
/// `spread` is that of every part's score, not only of each note's best.
#[must_use]
#[allow(clippy::cast_precision_loss)] // counts of notes
pub fn relevant(hits: &[Hit], spread: Spread, notes: &[Note], query: &str) -> Vec<Hit> {
    let Spread { count, mean, sd } = spread;
    let n = hits.len().max(1) as f32;
    let stands = |h: &Hit| {
        if sd > f32::EPSILON {
            (h.score - mean) / sd
        } else {
            0.0
        }
    };
    let best = hits.first().map_or(0.0, stands);
    let cut = if count < TOO_FEW || sd <= f32::EPSILON {
        f32::NEG_INFINITY
    } else if count < FEW {
        STANDS_OUT
    } else if best < best_stands_out(count as f32) {
        f32::INFINITY
    } else {
        (best * NEAR_BEST).max(STANDS_OUT)
    };

    let tell = telling(query);
    let holds: Vec<Vec<bool>> = hits
        .iter()
        .map(|h| notes.get(h.index).map_or_else(Vec::new, |n| held(n, &tell)))
        .collect();
    let weights: Vec<f32> = (0..tell.len())
        .map(|w| {
            let having = holds.iter().filter(|h| h.get(w) == Some(&true)).count();
            if having == 0 {
                0.0
            } else {
                (1.0 + n / having as f32).ln()
            }
        })
        .collect();
    let all: f32 = weights.iter().sum();
    let mut kept: Vec<(bool, f32, Hit)> = hits
        .iter()
        .zip(&holds)
        .filter_map(|(h, holds)| {
            let own: f32 = holds
                .iter()
                .zip(&weights)
                .filter(|(has, _)| **has)
                .map(|(_, w)| w)
                .sum();
            let coverage = if all > 0.0 { own / all } else { 0.0 };
            let z = stands(h);
            let every = !holds.is_empty() && holds.iter().all(|h| *h);
            (coverage >= 0.5 || z >= cut).then_some((every, z + WORDS_WORTH * coverage, *h))
        })
        .collect();
    // Stable, so equals stay in the order of their scores.
    kept.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.total_cmp(&a.1)));
    kept.into_iter().map(|(_, _, h)| h).collect()
}

#[cfg(test)]
mod tests {
    use blossom_core::{Document, Keywords};
    use blossom_index::records;

    use super::*;

    fn notes(titles: &[&str]) -> Vec<Note> {
        let org: String = format!("* {}\n", titles.join("\n* "));
        let doc = Document::parse(&org, Keywords::default());
        records("a.org", &doc, &Keywords::default(), 0)
            .into_iter()
            .map(Note::from)
            .collect()
    }

    /// The notes shown for `query`, given each one's score.
    fn shown(notes: &[Note], scores: &[f32], query: &str) -> Vec<usize> {
        let mut hits: Vec<Hit> = scores
            .iter()
            .enumerate()
            .map(|(index, &score)| Hit {
                index,
                score,
                part: 0,
            })
            .collect();
        hits.sort_by(|a, b| b.score.total_cmp(&a.score));
        relevant(&hits, Spread::of(scores), notes, query)
            .iter()
            .map(|h| h.index)
            .collect()
    }

    const TITLES: [&str; 10] = [
        "Groceries",
        "Crosswalk: load the file",
        "Fix the bike, what is left",
        "Rent for the task",
        "Dentist",
        "Holiday",
        "Reading",
        "Tomatoes",
        "Laptop",
        "Budget",
    ];
    /// No note stands out: 0.78 is 1.5 deviations above the average.
    const FLAT: [f32; 10] = [0.78, 0.75, 0.78, 0.77, 0.76, 0.75, 0.76, 0.77, 0.75, 0.77];

    #[test]
    fn a_question_finds_the_note_by_the_word_that_tells() {
        // S34 R2: one of the lowest scores, and "what is left" elsewhere.
        let n = notes(&TITLES);
        assert_eq!(shown(&n, &FLAT, "what is left for crosswalk task"), [1]);
        assert_eq!(shown(&n, &FLAT, "What's left for the CROSSWALKS?"), [1]);
    }

    #[test]
    fn nothing_close_shows_nothing() {
        // S34 R3, R4.
        let n = notes(&TITLES);
        assert_eq!(shown(&n, &FLAT, "football results"), [0usize; 0]);
        assert_eq!(
            absent_words("what is left for the football task", &n),
            ["football"]
        );
        assert_eq!(absent_words("what is left for crosswalk task", &n), [""; 0]);
        // Only words that make a question: none is worth a message.
        assert_eq!(absent_words("what is this about", &n), [""; 0]);
        // One that stands out is shown, without the runners-up.
        let mut scores = FLAT;
        scores[5] = 0.90;
        assert_eq!(shown(&n, &scores, "vacation"), [5]);
    }

    #[test]
    fn rare_words_weigh_more() {
        let n = notes(&[
            "Report for March",
            "Report for April",
            "Report for May",
            "Report for June",
            "Crosswalk columns",
            "Tea",
            "Milk",
            "Bread",
        ]);
        let flat = [0.7, 0.7, 0.7, 0.7, 0.7, 0.7, 0.7, 0.7];
        assert_eq!(shown(&n, &flat, "crosswalk report")[0], 4);
        // Both words, one with another ending.
        assert_eq!(shown(&n, &flat, "which column has the crosswalk")[0], 4);
    }

    #[test]
    fn words_and_endings() {
        assert!(same_word("column", "columns") && same_word("columns", "column"));
        assert!(same_word("задание", "задания") && same_word("diagram", "subdiagram"));
        assert!(!same_word("art", "part") && !same_word("bread", "breakfast"));
        assert_eq!(
            telling("What is left for crosswalk-2025 task?"),
            ["crosswalk-2025"]
        );
        assert_eq!(telling("email from Marta"), ["marta"]);
        assert_eq!(telling("what is left"), ["what", "is", "left"]);
        let n = notes(&["买牛奶和面包"]);
        assert_eq!(held(&n[0], &telling("牛奶")), [true]);
        assert_eq!(absent_words("咖啡", &n), [""; 0]);
    }
}
