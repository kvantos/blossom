# S35 Answers from your notes

Status: **Done**, released in 0.6.3 (agreed by the user, 2026-12-30). Builds on [S34](34-search-by-meaning-2.md) and the models of [S36](36-llama-and-clearer-summaries.md).

## Goal
Ask "what columns did we agree on for the crosswalk?" and get the answer itself, with the notes it comes from, on your own computer.

## Requirements
- R1 *(agreed)* The whole of every heading is read, in parts of about 150 words: its own text, and the text of an imported file (up to 256 KB, S20 R7). A detail at the end of a long email is found like one at its start.
- R1a *(agreed)* Each part knows where it is: its file, parent headings and title, and for an imported email who sent it to whom and when. Links count by their label, not their address.
- R1b *(agreed)* Text before a file's first heading is searched by meaning too.
- R1c *(agreed)* A result shows the lines of the part that matched, not the note's first line.
- R2 On the results of a search by meaning, **Answer** writes a short answer from the best passages, in the question's language. Searching itself stays as fast as now; nothing is written until asked.
- R3 Every answer lists its sources, a click opens each at its place, and the words it rests on are quoted from the note. A quote that isn't in the note is not shown.
- R4 When the passages don't hold the answer it says *"Your notes don't seem to say"*, with the closest notes.
- R5 "What is left for X" is answered from the notes' own TODO states and checkboxes, not by the model.
- R6 The answer appears as it is written and can be stopped. It uses the summary model already chosen in Settings → Import, or its server.

## Design
- **What is stored** (R1). Everything is a cache under `~/.cache/blossom/index/<folder>/` and can be made again from the notes, which stay the only original:
  - the index (tantivy): a record per heading with its text, tags, dates, and since S35 its parent headings and an email's people and date;
  - `text/<sha256>.txt`: the text of each imported PDF or document;
  - `semantic/<model>.bin`: a vector per part, under a hash of the part's text. No text in it: the parts are cut from the records again, the same way each time. So changing one paragraph makes one or two parts again, not the whole note.
- `parts.rs` cuts at blank lines, else at lines, sentences, words; about 220 tokens by an estimate that needs no tokenizer (a server has its own). The last short line is repeated in the next part. Models now read up to 512 tokens, so no part is cut short.
- On top of each part: `title - parent - its parent - file`, then an email's people. Measured on both multilingual models with 15 questions that have an answer and 10 that don't: title first showed the right note for 26 of 30, the path in its order for 24, the title alone for 24; hopeless questions still got a weak result in 5 of 20 with the title first, 7 with the path, 4 with the title alone.
- A note's score is its best part's. What stands out (S34 R3) is judged over all parts.

- Tried on 40 made-up emails of about 1,500 words with `multilingual-base` (2026-12-30): a line at the end of one was found by a question about it that shares some of its words, and the email by its sender's name. Reading them the first time took 2 min 20 s (401 parts, about 0.35 s each on a 2018 laptop processor, i7-8559U); a search after that about 1.5 s from the command line, model loading included. The vectors take 3 KB a part.

**Answers** (R2 to R6)
- `answer.rs`: the 6 closest parts go to the model with the question. It must write, in a grammar (S36 R9): the closest words, which note, *whether they answer the question*, and only after a yes the answer. That order is what makes a small model admit that the notes don't say: told only that it may say so, it still answered 7 of 8 hopeless questions.
- The quote is looked for in the notes, spaces, marks and case aside. When it isn't there it isn't shown, and the answer says it wasn't quoted exactly. When the model names the wrong note, the one with the words counts.
- After a no: "Your notes don't seem to say", with the closest words and their note. The model is careful and says no to words that do answer now and then, so they are worth a look.
- R5: a question with "left", "still to do", "осталось"… and a subject lists the TODO headings and unchecked boxes of every note whose file, parents or title has the subject's words. No model.
- Answers are written on the summaries' thread, which keeps one model loaded for both.

## Tasks
- [x] R1–R1c: whole headings in parts (tests `parts::tests`, `the_end_of_a_long_email_is_found`, `parents_people_and_intros_are_found_by_meaning`)
- [x] Try-out → go ahead, with llama.cpp and a stricter form
- [x] `answer.rs`: prompt, grammar, reading it, checking the quote, open tasks → R3–R5 (tests `answer::tests`)
- [x] Passages from the search thread, answers on the summaries' thread → R2, R6 (`an_answer_through_the_thread`)
- [x] The box above the results: button, writing with Stop, answer, none, what is left; download when the model isn't there (`snap_answers`)

## Decisions
- 2026-12-30 (user): about half a minute for an answer is fine when it is a long one. A graphics card should be usable, through Vulkan: the user's own computer is an ordinary laptop, but others may have a powerful card.
- 2026-12-30 (user): no real questions, the notes are from work. The try-out uses Wikipedia articles imported as notes, with questions and answers made from them.

## Try-out (2026-12-30)
22 Wikipedia articles (19 English, 3 Russian; about 100,000 words), half imported as emails with `blsm import`, half as notes with headings: 240 notes, 1,061 parts.
- **Finding:** with `multilingual-base`, the part holding the answer was among the first 6 for 23 of 24 questions, first for 17. Under 0.2 s a question. Reading the notes the first time took 8.5 minutes.
- **Answering, first set:** 32 questions, 24 with an answer in the text, 8 without. The form was chosen on these, so they flatter it. Gemma 4 E2B: 28 of 32 right, all 8 hopeless ones refused.
- **Answering, second set:** 24 new questions after the form was fixed, 14 with an answer, 10 without, through Blossom's own code. Gemma 4 E2B: 8 right; 1 arguable (Mary Anning's "first complete skeleton"); 3 refused, but showing the words that answer; 1 refused without them; 1 whose part wasn't found. Of the 10 hopeless, 9 refused; asked who the director of "the factory" is, it named an airport's. About 13 s an answer.
- **The other two on the second set** (judged by hand). SmolLM3: 9 right, 2 plainly wrong (trees felled at Tunguska, a sourdough's pH), 1 of the rest showing the right words; 2 of 10 hopeless answered; 43 s. LFM2: 8 right, one of them in English to a Russian question, 1 arguable; none of the 10 hopeless answered; 33 s. Part of the time other work was running, so the times are upper bounds.
- So Gemma 4 says no too often rather than too seldom. Wordings that said yes more easily were tried and made up answers to 3 of 6 hopeless questions; showing the closest words after a no does the same good without the harm.
- **Speed**, i7-8559U laptop, six parts to read, per answer: SmolLM3 in candle 71 s (one answer timed), in llama.cpp about 37 s; Gemma 4 E2B 13 s on the processor and 46 s on the built-in Intel graphics through Vulkan. So Vulkan is for separate cards only, not whenever it is there (S36 R3).
- Not tried: a separate graphics card, and the user's own notes.
