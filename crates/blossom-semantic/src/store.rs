//! The vector store: one normalised vector per distinct part of a note
//! ([`Parts`]), keyed by [`crate::text_hash`], saved as a small binary file.
//!
//! File layout, little-endian: `BLSV`, format version (u32), dims (u32),
//! id length (u32) and id bytes, count (u64), then per vector its hash (u64)
//! and `dims` f32s. A file that is missing, damaged, of another version or
//! for another embedder is ignored: the store starts empty and the next
//! sync rebuilds it.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::Write;
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use blossom_index::Note;

use crate::rank::{Spread, closest_parts, relevant};
use crate::{Embedder, Parts, SemanticError};

const MAGIC: &[u8; 4] = b"BLSV";
const VERSION: u32 = 1;

/// Vectors for an embedder, optionally backed by a file.
#[derive(Clone, Debug)]
pub struct VectorStore {
    id: String,
    dims: usize,
    file: Option<PathBuf>,
    vectors: HashMap<u64, Vec<f32>>,
}

/// How far a sync has got.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Progress {
    /// Passages embedded so far in this sync.
    pub done: usize,
    /// Passages this sync has to embed.
    pub total: usize,
}

/// What a sync did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SyncReport {
    /// Passages embedded.
    pub added: usize,
    /// Vectors dropped because no heading has that text any more.
    pub removed: usize,
    /// Passages still without a vector (the sync was stopped early).
    pub left: usize,
}

/// A part to answer from.
#[derive(Clone, Debug, PartialEq)]
pub struct Passage {
    /// Whose part, and which.
    pub hit: Hit,
    /// Its text, with the line saying where it is on top.
    pub text: String,
}

/// A search result: a note (by its position in the slice searched) and its
/// cosine similarity to the query, from -1 to 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hit {
    /// Index into the notes passed to [`VectorStore::search`].
    pub index: usize,
    /// Similarity of its closest part; higher is closer.
    pub score: f32,
    /// Which of the note's parts that is.
    pub part: usize,
}

impl VectorStore {
    /// Where the store for embedder `id` lives under `index_dir`.
    #[must_use]
    pub fn file_for(index_dir: &Path, id: &str) -> PathBuf {
        let name: String = id
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        index_dir.join("semantic").join(format!("{name}.bin"))
    }

    /// Deletes every store under `index_dir` (all embedders), so the next
    /// sync embeds everything again. Nothing there is fine.
    ///
    /// # Errors
    ///
    /// On I/O errors other than the folder missing.
    pub fn remove_all(index_dir: &Path) -> Result<(), SemanticError> {
        match fs::remove_dir_all(index_dir.join("semantic")) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
            _ => Ok(()),
        }
    }

    /// The store for `embedder` under `index_dir`, with whatever vectors
    /// its file holds; empty when the file is missing or unusable.
    #[must_use]
    pub fn open(index_dir: &Path, embedder: &dyn Embedder) -> VectorStore {
        let file = VectorStore::file_for(index_dir, embedder.id());
        let mut store = VectorStore::in_memory(embedder);
        if let Ok(bytes) = fs::read(&file)
            && let Some(vectors) = decode(&bytes, embedder.id(), embedder.dims())
        {
            store.vectors = vectors;
        }
        store.file = Some(file);
        store
    }

    /// An empty store that [`VectorStore::save`] doesn't write.
    #[must_use]
    pub fn in_memory(embedder: &dyn Embedder) -> VectorStore {
        VectorStore {
            id: embedder.id().to_string(),
            dims: embedder.dims(),
            file: None,
            vectors: HashMap::new(),
        }
    }

    /// Drops every vector, so the next sync makes them all again (S34 R1).
    pub fn clear(&mut self) {
        self.vectors.clear();
    }

    /// Number of vectors.
    #[must_use]
    pub fn len(&self) -> usize {
        self.vectors.len()
    }

    /// Whether there are no vectors.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.vectors.is_empty()
    }

    /// How many distinct parts have no vector yet.
    #[must_use]
    pub fn pending(&self, parts: &Parts) -> usize {
        missing(&self.vectors, parts).len()
    }

    /// Embeds the `parts` that have no vector, `batch` at a
    /// time, and drops vectors no note uses any more. `progress` hears
    /// after every batch; returning `Break` stops early, keeping the
    /// vectors made so far. Doesn't save: call [`VectorStore::save`].
    ///
    /// # Errors
    ///
    /// When the embedder fails or returns the wrong shape; vectors from
    /// earlier batches are kept.
    pub fn sync(
        &mut self,
        embedder: &dyn Embedder,
        parts: &Parts,
        batch: usize,
        progress: &mut dyn FnMut(Progress) -> ControlFlow<()>,
    ) -> Result<SyncReport, SemanticError> {
        let wanted: HashSet<u64> = parts.all().iter().map(|(h, _)| *h).collect();
        let before = self.vectors.len();
        self.vectors.retain(|h, _| wanted.contains(h));
        let mut report = SyncReport {
            removed: before - self.vectors.len(),
            ..SyncReport::default()
        };
        let todo = missing(&self.vectors, parts);
        let total = todo.len();
        for chunk in todo.chunks(batch.max(1)) {
            let texts: Vec<&str> = chunk.iter().map(|(_, t)| *t).collect();
            let vectors = embedder.embed_passages(&texts)?;
            if vectors.len() != chunk.len() {
                return Err(SemanticError::Shape {
                    expected: chunk.len(),
                    got: vectors.len(),
                });
            }
            for ((hash, _), v) in chunk.iter().zip(vectors) {
                self.vectors.insert(*hash, self.normalised(v)?);
            }
            report.added += chunk.len();
            let step = Progress {
                done: report.added,
                total,
            };
            if progress(step).is_break() {
                break;
            }
        }
        report.left = total - report.added;
        Ok(report)
    }

    /// The `limit` parts closest to `query`, best first, several of one note
    /// if they are: what an answer is written from (S35 R2).
    ///
    /// # Errors
    ///
    /// When the query can't be embedded.
    pub fn passages(
        &self,
        embedder: &dyn Embedder,
        query: &str,
        notes: &[Note],
        limit: usize,
    ) -> Result<Vec<Passage>, SemanticError> {
        let q = self.normalised(embedder.embed_query(query)?)?;
        let parts = Parts::of(notes);
        let mut found = Vec::with_capacity(parts.all().len());
        for index in 0..parts.notes() {
            for (part, (hash, text)) in parts.note(index).iter().enumerate() {
                if let Some(v) = self.vectors.get(hash) {
                    let score = v.iter().zip(&q).map(|(a, b)| a * b).sum();
                    found.push((Hit { index, score, part }, text.as_str()));
                }
            }
        }
        let mut best = closest_parts(&found, query);
        best.truncate(limit);
        Ok(best
            .into_iter()
            .map(|(hit, text)| Passage {
                hit,
                text: text.to_string(),
            })
            .collect())
    }

    /// Notes close in meaning to `query`, at most `limit`: those holding
    /// the query's words first, then the rest by similarity (see
    /// [`relevant`]). Notes without a vector (not synced yet) are left out.
    ///
    /// # Errors
    ///
    /// When the embedder fails or returns the wrong shape.
    pub fn search(
        &self,
        embedder: &dyn Embedder,
        query: &str,
        notes: &[Note],
        limit: usize,
    ) -> Result<Vec<Hit>, SemanticError> {
        let q = self.normalised(embedder.embed_query(query)?)?;
        let parts = Parts::of(notes);
        let mut scores = Vec::with_capacity(parts.all().len());
        let mut hits: Vec<Hit> = Vec::with_capacity(notes.len());
        for index in 0..parts.notes() {
            let mut best: Option<Hit> = None;
            for (part, (hash, _)) in parts.note(index).iter().enumerate() {
                let Some(v) = self.vectors.get(hash) else {
                    continue;
                };
                let score = v.iter().zip(&q).map(|(a, b)| a * b).sum();
                scores.push(score);
                if best.is_none_or(|b| score > b.score) {
                    best = Some(Hit { index, score, part });
                }
            }
            hits.extend(best);
        }
        hits.sort_by(|a, b| b.score.total_cmp(&a.score).then(a.index.cmp(&b.index)));
        let mut hits = relevant(&hits, Spread::of(&scores), notes, query);
        hits.truncate(limit);
        Ok(hits)
    }

    /// Writes the file (through a temporary file, so a crash never leaves
    /// half of one). Does nothing for an in-memory store.
    ///
    /// # Errors
    ///
    /// On I/O errors.
    pub fn save(&self) -> Result<(), SemanticError> {
        // Unique per process and save, so the app and `blsm` saving at once
        // never write into the same temporary file.
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let Some(file) = &self.file else {
            return Ok(());
        };
        if let Some(dir) = file.parent() {
            fs::create_dir_all(dir)?;
        }
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let tmp = file.with_extension(format!("bin.{}-{n}.tmp", std::process::id()));
        let written = (|| {
            let mut out = fs::File::create(&tmp)?;
            out.write_all(&encode(&self.id, self.dims, &self.vectors))?;
            out.sync_all()?;
            drop(out);
            fs::rename(&tmp, file)
        })();
        if written.is_err() {
            let _ = fs::remove_file(&tmp);
        }
        Ok(written?)
    }

    /// `v` scaled to length 1 (a zero vector stays zero), after checking
    /// its length.
    fn normalised(&self, mut v: Vec<f32>) -> Result<Vec<f32>, SemanticError> {
        if v.len() != self.dims {
            return Err(SemanticError::Shape {
                expected: self.dims,
                got: v.len(),
            });
        }
        let norm = v.iter().map(|x| x * x).sum::<f32>().sqrt();
        if norm > 0.0 {
            for x in &mut v {
                *x /= norm;
            }
        }
        Ok(v)
    }
}

/// Distinct parts without a vector, in order.
fn missing<'a>(vectors: &HashMap<u64, Vec<f32>>, parts: &'a Parts) -> Vec<(u64, &'a str)> {
    let mut seen = HashSet::new();
    parts
        .all()
        .iter()
        .filter(|(h, _)| !vectors.contains_key(h) && seen.insert(*h))
        .map(|(h, t)| (*h, t.as_str()))
        .collect()
}

fn encode(id: &str, dims: usize, vectors: &HashMap<u64, Vec<f32>>) -> Vec<u8> {
    let mut out = Vec::with_capacity(32 + id.len() + vectors.len() * (8 + dims * 4));
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&VERSION.to_le_bytes());
    out.extend_from_slice(&u32::try_from(dims).unwrap_or(u32::MAX).to_le_bytes());
    out.extend_from_slice(&u32::try_from(id.len()).unwrap_or(u32::MAX).to_le_bytes());
    out.extend_from_slice(id.as_bytes());
    out.extend_from_slice(&(vectors.len() as u64).to_le_bytes());
    // Sorted, so the same vectors always make the same file.
    let mut keys: Vec<&u64> = vectors.keys().collect();
    keys.sort_unstable();
    for k in keys {
        out.extend_from_slice(&k.to_le_bytes());
        for x in &vectors[k] {
            out.extend_from_slice(&x.to_le_bytes());
        }
    }
    out
}

/// The vectors in `bytes`, or `None` unless it is a whole, current-version
/// file for embedder `id` with `dims`-long vectors.
fn decode(bytes: &[u8], id: &str, dims: usize) -> Option<HashMap<u64, Vec<f32>>> {
    let mut r = Reader(bytes);
    if r.take(4)? != MAGIC || r.u32()? != VERSION || usize::try_from(r.u32()?).ok()? != dims {
        return None;
    }
    let id_len = usize::try_from(r.u32()?).ok()?;
    if r.take(id_len)? != id.as_bytes() {
        return None;
    }
    let count = usize::try_from(r.u64()?).ok()?;
    // Checked before allocating, so a damaged count can't ask for too much.
    if r.0.len() != count.checked_mul(8 + dims * 4)? {
        return None;
    }
    let mut vectors = HashMap::with_capacity(count);
    for _ in 0..count {
        let hash = r.u64()?;
        let v = (0..dims).map(|_| r.f32()).collect::<Option<Vec<f32>>>()?;
        vectors.insert(hash, v);
    }
    Some(vectors)
}

/// Reads little-endian values off the front of a byte slice.
struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        if self.0.len() < n {
            return None;
        }
        let (head, rest) = self.0.split_at(n);
        self.0 = rest;
        Some(head)
    }

    fn u32(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }

    fn u64(&mut self) -> Option<u64> {
        Some(u64::from_le_bytes(self.take(8)?.try_into().ok()?))
    }

    fn f32(&mut self) -> Option<f32> {
        Some(f32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use blossom_core::{Document, Keywords};
    use blossom_index::records;

    use super::*;
    use crate::TestEmbedder;

    fn notes(text: &str) -> Vec<Note> {
        let doc = Document::parse(text, Keywords::default());
        records("a.org", &doc, &Keywords::default(), 0)
            .into_iter()
            .map(Note::from)
            .collect()
    }

    #[test]
    fn keeps_what_stands_out_and_word_matches_first() {
        // S16 R2, R3: e5's scores for "diagram" over eleven headings; the
        // last, weakest one holds the word.
        let text: String = (0..11)
            .map(|i| {
                if i == 10 {
                    "* draw a Diagram\n".to_string()
                } else {
                    format!("* note {i}\n")
                }
            })
            .collect();
        let ns = notes(&text);
        let scores = [
            0.813, 0.809, 0.784, 0.784, 0.784, 0.783, 0.782, 0.777, 0.771, 0.767, 0.766,
        ];
        let hits: Vec<Hit> = scores
            .iter()
            .enumerate()
            .map(|(index, &score)| Hit {
                index,
                score,
                part: 0,
            })
            .collect();
        let order: Vec<usize> = relevant(&hits, Spread::of(&scores), &ns, "diagram")
            .iter()
            .map(|h| h.index)
            .collect();
        // The word match leads; then only the two that stand out.
        assert_eq!(order, [10, 0, 1]);
        // Nothing to judge by with few notes: all are kept.
        let few = vec![
            Hit {
                index: 1,
                score: 0.9,
                part: 0,
            },
            Hit {
                index: 2,
                score: 0.1,
                part: 0,
            },
        ];
        assert_eq!(relevant(&few, Spread::of(&[0.9, 0.1]), &ns, "zzz").len(), 2);
    }

    fn sync(store: &mut VectorStore, e: &dyn Embedder, notes: &[Note]) -> SyncReport {
        store
            .sync(e, &Parts::of(notes), 2, &mut |_| ControlFlow::Continue(()))
            .unwrap()
    }

    /// Counts the passages it is asked to embed.
    struct Counting {
        inner: TestEmbedder,
        passages: Cell<usize>,
    }

    impl Embedder for Counting {
        fn id(&self) -> &str {
            self.inner.id()
        }
        fn dims(&self) -> usize {
            self.inner.dims()
        }
        fn embed_passages(&self, texts: &[&str]) -> Result<Vec<Vec<f32>>, SemanticError> {
            self.passages.set(self.passages.get() + texts.len());
            self.inner.embed_passages(texts)
        }
        fn embed_query(&self, text: &str) -> Result<Vec<f32>, SemanticError> {
            self.inner.embed_query(text)
        }
    }

    #[test]
    fn ranks_by_meaning_of_shared_words() {
        let e = TestEmbedder::new(64);
        let n = notes("* Buy milk\nand bread\n* Fix the bike\n* Call the vet about the cat\n");
        let mut s = VectorStore::in_memory(&e);
        assert_eq!(s.pending(&Parts::of(&n)), 3);
        assert_eq!(sync(&mut s, &e, &n).added, 3);
        let hits = s.search(&e, "bread and milk", &n, 2).unwrap();
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0].index, 0);
        assert!(hits[0].score > hits[1].score);
        assert!(hits[0].score <= 1.0 + 1e-6);
    }

    #[test]
    fn an_imported_file_is_found_by_its_meaning() {
        // S20 R7: the note says little; the file it imported says more.
        let e = TestEmbedder::new(64);
        let mut n = notes("* Invoice 2026-114\nA bill.\n* Fix the bike\n");
        // The words are at the very end (S35 R1).
        n[0].record.attachment_text = format!(
            "{}\nHosting and support for October",
            "padding goes here\n".repeat(400)
        );
        let parts = Parts::of(&n);
        assert!(parts.note(0).len() > 5);
        let mut s = VectorStore::in_memory(&e);
        sync(&mut s, &e, &n);
        let hits = s.search(&e, "october hosting support", &n, 1).unwrap();
        assert_eq!((hits[0].index, hits[0].part), (0, parts.note(0).len() - 1));
        assert_eq!(
            crate::matching_lines(&n[0], hits[0].part, "october hosting support"),
            "Hosting and support for October"
        );
    }

    #[test]
    fn the_end_of_a_long_email_is_found() {
        // S35 R1, R1a.
        let e = TestEmbedder::new(256);
        let mail = (0..200)
            .map(|i| format!("Greetings number {i} and more of it."))
            .collect::<Vec<_>>()
            .join("\n\n");
        let n = notes(&format!(
            "* Re: plans\n:PROPERTIES:\n:FROM: Anna\n:SHA256: 1\n:END:\n{mail}\n\nWe agreed on \
             columns source, target and validity.\n* Tea\n* Milk\n* Bread\n"
        ));
        let mut s = VectorStore::in_memory(&e);
        sync(&mut s, &e, &n);
        let query = "columns source target validity";
        let hits = s.search(&e, query, &n, 5).unwrap();
        assert_eq!(hits[0].index, 0);
        assert!(crate::matching_lines(&n[0], hits[0].part, query).starts_with("We agreed on"));
        // By who sent it.
        assert_eq!(s.search(&e, "Anna", &n, 5).unwrap()[0].index, 0);
    }

    #[test]
    fn sync_embeds_only_new_text_and_drops_unused() {
        let e = Counting {
            inner: TestEmbedder::new(32),
            passages: Cell::new(0),
        };
        let mut s = VectorStore::in_memory(&e);
        // Two headings with the same text share one vector.
        let n = notes("* one\n* two\n* two\n");
        assert_eq!(sync(&mut s, &e, &n).added, 2);
        assert_eq!(e.passages.get(), 2);
        // Inserting a heading before the others embeds only it.
        let n = notes("* zero\n* one\n* two\n* two\n");
        let r = sync(&mut s, &e, &n);
        assert_eq!((r.added, r.removed), (1, 0));
        assert_eq!(e.passages.get(), 3);
        // A removed heading's vector goes.
        let n = notes("* zero\n* two\n");
        let r = sync(&mut s, &e, &n);
        assert_eq!((r.added, r.removed), (0, 1));
        assert_eq!(s.len(), 2);
    }

    #[test]
    fn sync_stops_when_asked_and_resumes() {
        let e = TestEmbedder::new(8);
        let n = notes("* a\n* b\n* c\n* d\n* e\n");
        let mut s = VectorStore::in_memory(&e);
        let mut seen = Vec::new();
        let r = s
            .sync(&e, &Parts::of(&n), 2, &mut |p| {
                seen.push(p);
                ControlFlow::Break(())
            })
            .unwrap();
        assert_eq!(seen, [Progress { done: 2, total: 5 }]);
        assert_eq!((r.added, r.left), (2, 3));
        assert_eq!(s.pending(&Parts::of(&n)), 3);
        // Unsynced notes are left out of results.
        assert_eq!(s.search(&e, "c", &n, 10).unwrap().len(), 2);
        assert_eq!(sync(&mut s, &e, &n).added, 3);
    }

    #[test]
    fn saves_and_reopens_and_ignores_unusable_files() {
        let dir = tempfile::tempdir().unwrap();
        let e = TestEmbedder::new(16);
        let n = notes("* Buy milk\n* Fix the bike\n");
        let mut s = VectorStore::open(dir.path(), &e);
        assert!(s.is_empty());
        sync(&mut s, &e, &n);
        s.save().unwrap();
        let file = VectorStore::file_for(dir.path(), "test-16");
        assert_eq!(file, dir.path().join("semantic/test-16.bin"));
        let again = VectorStore::open(dir.path(), &e);
        assert_eq!(again.pending(&Parts::of(&n)), 0);
        assert_eq!(
            again.search(&e, "milk", &n, 1).unwrap(),
            s.search(&e, "milk", &n, 1).unwrap()
        );
        // Another embedder has its own file.
        assert!(VectorStore::open(dir.path(), &TestEmbedder::new(8)).is_empty());
        // A truncated or foreign file starts empty, and is replaced on save.
        let bytes = fs::read(&file).unwrap();
        fs::write(&file, &bytes[..bytes.len() - 1]).unwrap();
        assert!(VectorStore::open(dir.path(), &e).is_empty());
        fs::write(&file, b"junk").unwrap();
        let mut s = VectorStore::open(dir.path(), &e);
        assert!(s.is_empty());
        sync(&mut s, &e, &n);
        s.save().unwrap();
        assert_eq!(fs::read(&file).unwrap(), bytes);
        // Removing all stores, twice.
        VectorStore::remove_all(dir.path()).unwrap();
        assert!(!file.exists());
        VectorStore::remove_all(dir.path()).unwrap();
    }

    #[test]
    fn file_names_are_safe() {
        let f = VectorStore::file_for(Path::new("/i"), "server/nomic embed:v1.5");
        assert_eq!(f, Path::new("/i/semantic/server_nomic_embed_v1.5.bin"));
    }

    #[test]
    fn wrong_shapes_are_errors() {
        struct Bad;
        impl Embedder for Bad {
            fn id(&self) -> &'static str {
                "bad"
            }
            fn dims(&self) -> usize {
                4
            }
            fn embed_passages(&self, _: &[&str]) -> Result<Vec<Vec<f32>>, SemanticError> {
                Ok(vec![vec![1.0; 3]])
            }
            fn embed_query(&self, _: &str) -> Result<Vec<f32>, SemanticError> {
                Ok(Vec::new())
            }
        }
        let mut s = VectorStore::in_memory(&Bad);
        let n = notes("* a\n");
        let err = s.sync(&Bad, &Parts::of(&n), 8, &mut |_| ControlFlow::Continue(()));
        assert!(matches!(
            err,
            Err(SemanticError::Shape {
                expected: 4,
                got: 3
            })
        ));
        assert!(s.search(&Bad, "a", &n, 1).is_err());
    }
}
