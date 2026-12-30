# S35 Answers from your notes

Status: **Draft** (idea: user, 2026-12-30). Builds on [S34](34-search-by-meaning-2.md) and the summary models of [S20](20-import-files-and-emails.md).

## Goal
Ask "what columns did we agree on for the crosswalk?" and get the answer itself, with the notes it comes from, on your own computer.

## Requirements *(proposed)*
- R1 Passages: a long note or imported file is searched in parts of about 200 words, each knowing its file, parent headings, tags and status, so a detail deep in a long note is found. Text before a file's first heading too.
- R2 On the results of a search by meaning, **Answer** writes a short answer from the best passages, in the question's language. Searching itself stays as fast as now; nothing is written until asked.
- R3 Every answer lists its sources, a click opens each at its place, and the words it rests on are quoted from the note. A quote that isn't in the note is not shown.
- R4 When the passages don't hold the answer it says *"Your notes don't say"*, with the closest notes.
- R5 "What is left for X" is answered from the notes' own TODO states and checkboxes, not by the model.
- R6 The answer appears as it is written and can be stopped. It uses the summary model already chosen in Settings → Import, or its server.

## Design *(proposed)*
- Already there: the search, the local models (SmolLM3 3B, LFM2 2.6B, a server), their downloads, the background thread. New: passages (R1), the prompt, checking the quotes, the answer's view.
- Speed: a summary of one document takes the built-in model about 20 s on a laptop's CPU (S20), so an answer from four or five passages should take about as long or somewhat longer. To be measured.
- Risk: a 3B model can misread or mix up notes. R3 and R4 are what makes that visible. So first a try-out: 20 to 30 questions with known answers, some with none, on both models and a server; build it only if the answers hold.

## Tasks
- [ ] R1 passages (useful for search by itself)
- [ ] Try-out with real questions → decide
- [ ] R2–R6

## Open questions
1. Is about half a minute for an answer all right with the built-in model, or should this be for a server (Ollama) or a graphics card only?
2. A question set needs real questions: can the user give 10 or so, with where the answer is?
