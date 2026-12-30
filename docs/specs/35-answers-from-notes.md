# S35 Answers from your notes

Status: **Draft** (idea: user, 2026-12-30), except R1, which is **agreed** and built first (user, 2026-12-30: the whole of a heading, imported emails above all). Builds on [S34](34-search-by-meaning-2.md) and the summary models of [S20](20-import-files-and-emails.md).

## Goal
Ask "what columns did we agree on for the crosswalk?" and get the answer itself, with the notes it comes from, on your own computer.

## Requirements *(proposed)*
- R1 *(agreed)* The whole of every heading is read, in parts of about 150 words: its own text, and the text of an imported file (up to 256 KB, S20 R7). A detail at the end of a long email is found like one at its start.
- R1a *(agreed)* Each part knows where it is: its file, parent headings and title, and for an imported email who sent it to whom and when. Links count by their label, not their address.
- R1b *(agreed)* Text before a file's first heading is searched by meaning too.
- R1c *(agreed)* A result shows the lines of the part that matched, not the note's first line.
- R2 On the results of a search by meaning, **Answer** writes a short answer from the best passages, in the question's language. Searching itself stays as fast as now; nothing is written until asked.
- R3 Every answer lists its sources, a click opens each at its place, and the words it rests on are quoted from the note. A quote that isn't in the note is not shown.
- R4 When the passages don't hold the answer it says *"Your notes don't say"*, with the closest notes.
- R5 "What is left for X" is answered from the notes' own TODO states and checkboxes, not by the model.
- R6 The answer appears as it is written and can be stopped. It uses the summary model already chosen in Settings → Import, or its server.

## Design
- **What is stored** (R1). Everything is a cache under `~/.cache/blossom/index/<folder>/` and can be made again from the notes, which stay the only original:
  - the index (tantivy): a record per heading with its text, tags, dates, and since S35 its parent headings and an email's people and date;
  - `text/<sha256>.txt`: the text of each imported PDF or document;
  - `semantic/<model>.bin`: a vector per part, under a hash of the part's text. No text in it: the parts are cut from the records again, the same way each time. So changing one paragraph makes one or two parts again, not the whole note.
- `parts.rs` cuts at blank lines, else at lines, sentences, words; about 220 tokens by an estimate that needs no tokenizer (a server has its own). The last short line is repeated in the next part. Models now read up to 512 tokens, so no part is cut short.
- On top of each part: `title - parent - its parent - file`, then an email's people. Measured on both multilingual models with 15 questions that have an answer and 10 that don't: title first showed the right note for 26 of 30, the path in its order for 24, the title alone for 24; hopeless questions got a (weak) result in 5 to 7 of 20 either way.
- A note's score is its best part's. What stands out (S34 R3) is judged over all parts.

*(proposed, for the answers)*
- Already there: the search, the local models (SmolLM3 3B, LFM2 2.6B, a server), their downloads, the background thread. New: passages (R1), the prompt, checking the quotes, the answer's view.
- Speed: a summary of one document takes the built-in model about 20 s on a laptop's CPU (S20), so an answer from four or five passages should take about as long or somewhat longer. To be measured.
- Risk: a 3B model can misread or mix up notes. R3 and R4 are what makes that visible. So first a try-out: 20 to 30 questions with known answers, some with none, on both models and a server; build it only if the answers hold.

## Tasks
- [ ] R1–R1c: whole headings in parts (tests `parts::tests`, `the_end_of_a_long_email_is_found`, `parents_people_and_intros_are_found_by_meaning`)
- [ ] Try-out with real questions → decide
- [ ] R2–R6

## Open questions
1. Is about half a minute for an answer all right with the built-in model, or should this be for a server (Ollama) or a graphics card only?
2. A question set needs real questions: can the user give 10 or so, with where the answer is?
