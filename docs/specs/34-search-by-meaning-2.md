# S34 Search by meaning: questions, honest results, refresh

Status: **Done** (user, 2026-12-30). Changes [S16](16-search-results-and-models.md) R2 and R3.

## Goal
A question typed as you would ask it ("what is left for crosswalk task") finds the notes about it, says so when there are none, and what the search knows can be read again with one button.

## Requirements
- R1 **Refresh.** Settings → Search by meaning has **Read all notes again**: every file is read again, every vector is thrown away and made again, with the usual progress. It works before the first search too. It can't be pressed while that runs or while the model downloads.
- R2 **The words that tell.** Words that only make the question (what, is, left, for, task, что, осталось …) don't count as search words, unless there are no others. A note is a word match when it holds the words that tell, whole or with another ending (column/columns); a rare word counts more than a common one. Notes holding all of them come first (S16 R3 as before), then the rest by meaning and words together.
- R3 **No match, no results.** Notes are shown for their meaning only when the best one clearly stands out from the rest; otherwise *"Nothing close in meaning to …"*.
- R4 When a word that tells is in no note, the results say so: *"No note has the word “crosswalk”."*

## Design
- Cause (measured 2026-12-30 with 20 notes, 11 questions that have an answer there and 10 that don't, on `multilingual` and `multilingual-base`): the model ranks well (the right note first for 10 of 11 with `multilingual-base`), but
  - the word boost of S16 R3 wanted every word of the query, "what" and "is" included, so a question never got it;
  - the cut-off of one standard deviation let 2 to 5 unrelated notes through for each of the 10 questions without an answer.
- R3: with `z` a note's distance above the average score in standard deviations, the best of 20 notes had `z` ≥ 2.0 for all 11 good questions, and < 2.0 for 9 of 10 hopeless ones (either model). By chance alone the best of more notes is further out (about `0.5 + 0.45 ln n`), and on 11 of the user's notes a right one had 1.96 (S16). So: nothing by meaning unless the best has `z` ≥ `0.65 + 0.45 ln n` (2.0 for 20 notes), at most 2.5 since larger folders weren't measured; then those with at least 0.6 of the best's `z`, and never below 1. Under 8 notes `z` can't tell, so the old rule stays.
- R2: `rank.rs`. A word's weight is `ln(1 + notes / notes holding it)`; a note's coverage is the weight of the words it holds over that of the words held by any note. Order: full coverage first, then `z + 2 × coverage`. A coverage of at least a half is shown whatever its `z`.
- R1: `Request::RefreshMeaning` clears and syncs the index, then `meaning::In::Refresh` empties the store.

## Tasks
- [x] Ranking (tests `rank::tests`, `bert::tests::relevance_set` with questions, both ways) → R2, R3
- [x] Words no note has, in the app and `blsm` → R4
- [x] Read all notes again (test `refresh_reads_every_note_again`) → R1

## Review of the search by meaning code (2026-12-30)
Fixed here: the first two are R2 and R3. Left for S35, since both change what is stored; done there as R1 to R1b the same day, except tags and status:
- A heading is one vector made from its first 256 tokens (about 180 words). What a long note says further down, or most of an imported file, can't be found by meaning.
- A vector knows only the heading's own title and text: not its parent headings, file, tags or status. "Load the 2025 file" under *Crosswalk* doesn't know it is about the crosswalk, and "what is left" can't prefer open tasks.
- Text before a file's first heading isn't searched by meaning at all (it is by words).

No fault found in the store file (damaged, cut or foreign files are ignored; written whole or not at all), in keeping it up to date after edits, or in stopping and carrying on.

## Decisions
- 2026-12-30 (user): a button to refresh what search by meaning stores; review the code; "what is left for crosswalk task" found unrelated notes.
