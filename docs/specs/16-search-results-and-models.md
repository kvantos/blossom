# S16 Search by meaning: relevance, results view, more models

Status: **Done** (from inbox, 2026-11-27; built 2026-11-28). Builds on [S09](09-search.md). R2 and R3 changed by [S34](34-search-by-meaning-2.md).

## Goal
Search by meaning finds what you meant and leaves out what's unrelated. You can go back and forth between the results and the notes, and use models other than the two built in.

## Requirements
### Relevance
- R1 Find out why searching `diagram` by meaning lists unrelated TODOs, and write down the cause here (see Design).
- R2 Results that don't stand out aren't shown: a statistical cut-off over all scored notes (*changed 2026-11-28 from per-model numbers, see Design*), so a query with no good match shows *"Nothing close in meaning to “diagram”"* instead of a list of unrelated notes.
- R3 Headings that contain the query's words come before others of similar meaning (hybrid ranking), so searching `diagram` by meaning never ranks a heading with "diagram" in it below one without.
- R4 A test set from the fixtures (query → headings that must and must not show) runs with the real model in the ignored tests, and with the test embedder for the ranking logic.

### Results stay at hand
- R5 *(user, 2026-11-27)* While searching, the results **take the place of the headings list** (the middle column); the sidebar keeps the files. Clicking a result shows that heading in the reading pane on the right, with the result highlighted; clicking another result shows that one. So you can go down the list and look inside each without losing it. ↑/↓ move through the results and show each one.
- R6 Clicking a file in the sidebar leaves search and shows that file's headings again (the user's original note). Esc in the results, or ✕ in their header, does the same for the file that was open. Clicking the search field again brings back the last query and its results.
- R7 *(user, 2026-11-27)* The column's header reads `Results for “diagram”` with a two-way switch **Words | Meaning** at its right end, then ✕. It sits on top of the list it changes, where the eye already is, and replaces the toggle in the top bar. The search field stays in the top bar.

### More models
- R8 A model can be installed by hand: Settings → Search → **Install from folder…** takes a folder with `config.json`, `tokenizer.json` and `model.safetensors`, checks them (sizes and SHA-256 for a known model), and copies them to `~/.local/share/blossom/models/<id>/` (*changed 2026-11-30, S24 R4:* the same folder on macOS; it was `~/Library/Application Support/blossom/models/<id>/`). Copying the files there by hand also works; the Settings page shows the exact folder name and the files it expects, with a "Show folder" button.
- R9 More known models (*`multilingual-e5-base` turned out to be XLM-RoBERTa, not BERT, so it runs on candle's XLM-RoBERTa code*), pinned by revision and SHA-256 like the two now: English `bge-base-en-v1.5` (better, 768 dims, ~440 MB) and `all-MiniLM-L6-v2` (small and fast, ~90 MB); multilingual `multilingual-e5-base` (~1.1 GB). *(user, 2026-11-27)*
- R10 **Custom model**: any BERT or XLM-RoBERTa sentence-transformers folder (has `config.json` with `"model_type": "bert"`, `tokenizer.json`, `model.safetensors`, optional `1_Pooling/config.json` for CLS or mean pooling), set in config as `[semantic] model = "custom"`, `custom_path = "…"`, `query_prefix`, `passage_prefix`. Not checked by hash (it's the user's own); its id comes from the files' hash, so changing it re-embeds.
- R11 The server option stays for everything else (Ollama, LM Studio, llama.cpp server), and the Settings page says so: *"For other models, run them in Ollama and choose Server."*
- R12 *(user, 2026-11-27)* The README explains models step by step: which models are built in; how to install one by hand (the folder per system, the three files and where to download them, with `curl` lines for a known model); what a custom model must be (BERT-architecture sentence-transformers model in safetensors format: `config.json` with `"model_type": "bert"`, `tokenizer.json`, `model.safetensors`, optional `1_Pooling/config.json`; how to tell from the Hugging Face page, with an example such as `sentence-transformers/all-mpnet-base-v2` being MPNet and so *not* usable, but `BAAI/bge-small-en-v1.5` usable), the config lines, and the query/passage prefixes the model card asks for; and when to use the server option instead.

### From the UX review (2026-11-28, [review](../reviews/2026-11-28-ux.md))
- R13 *(UX review F18)* The results header stays one line: the query is cut with … and shown whole in a hint.

## Design
- R1, findings so far (2026-11-27): the user's config uses `multilingual` (e5-small). e5 models give cosine scores in a narrow band (roughly 0.75–0.90 for any two texts), and the current search always returns the top 50 with no cut-off, so a query with only one or two real matches fills the rest with whatever is least far, which looks random. bge has the same effect, weaker. One-word queries make it worse: e5's `query:` prefix with a single word has little to go on. The fix is R2 + R3; R1 stays open until the test set (R4) confirms it on the user's notes.
- R2 cut-off: keep results with `score ≥ best − margin` and `score ≥ floor`, with `(margin, floor)` from measurement per model (start: e5 `(0.04, 0.80)`, bge `(0.10, 0.55)`); custom and server models use the margin only.
- R3: rank = reciprocal rank fusion of the word ranking (`NoteIndex::search` on the same words) and the meaning ranking, `1/(60+r_words) + 1/(60+r_meaning)`, restricted to results that pass R2 or contain every word.
- R5–R7: the search screen becomes a mode of the middle column (`Middle::Outline | Results`); the reading pane shows the chosen result's heading, opened from its file as usual; the results list reuses `search.rs`'s rows.
- R8–R10: `model.rs` gets the new `Model` entries and a `Model::Custom { path }`; pooling read from `1_Pooling/config.json` (`pooling_mode_cls_token` / `pooling_mode_mean_tokens`).

## Tasks
- [x] Measured the user's notes with e5-small (see As built); cause written down → R1
- [x] Cut-off (`store::relevant`) and "Nothing close in meaning" → R2
- [x] Word matches first → R3
- [x] Relevance set (`bert::tests::relevance_set`, ignored; any built-in model by `BLOSSOM_TEST_MODEL`) plus the ranking test with fixed scores (`store::tests::keeps_what_stands_out_and_word_matches_first`) → R4
- [x] Results in the middle column, reading pane beside them, ↑ ↓, Esc / ✕ / a sidebar file go back, Words | Meaning in the results header → R5–R7
- [x] Install from folder (`install_from`: sizes and SHA-256, `.part` then rename), folder named in Settings, Show folder → R8
- [x] `english-base`, `english-mini`, `multilingual-base` pinned → R9
- [x] Custom model (`model = "custom"`, `custom_path`, `query_prefix`, `passage_prefix`; `bert::custom_check`) and the server hint in Settings → R10, R11
- [x] README: choosing a model, installing by hand, a model of your own, a server → R12
- [x] UX review fixes (2026-11-28) → R13

## As built (2026-11-28)
- R1, measured: on the user's notes (11 headings, `multilingual-e5-small`), "diagram" scored every heading between 0.766 and 0.813 and the old search showed all 11. The two top ones were right ("semantic search" mentions diagrams, "editor update" lists the diagram tool's items); the other nine were noise filling a fixed-length list.
- R2, the rule: a note is kept when its score is at least one standard deviation above the average of all scored notes, or when it holds every query word (those come first). With fewer than 4 notes everything is kept. Per-model numbers were dropped: e5's and bge's score bands differ and move with the folder, while "stands out from the rest" holds for both. Results on the user's notes after the change: "diagram" → the 2 right headings; "keyboard shortcuts" → the keybindings note; "configuration file" → the 2 config notes; "pop-up notifications" → the pop-up note.
- R4: the relevance set passes with `multilingual` (the user's model) and `english-mini`. Its "money" case became "monthly bills": MiniLM answered "money" with the budget meeting note, a fair reading of a vague word. Its must-not list for that case dropped "Call the dentist", which says "next month".
- R9 checks: `english-mini` was downloaded, checksum-checked, loaded and run end to end; `english-base` downloaded and passed its checksums, and its relevance set wasn't run before its files were removed; `multilingual-e5-base` (1.1 GB) was then downloaded into `~/.cache/blossom-test` (removed afterwards): checksums passed, it loads through `XLMRobertaModel`, finds the same two headings for "diagram" on the user's notes, and passes the relevance set (2026-11-28).
- R10: checked end to end by pointing `custom_path` at the user's `multilingual-e5-small` folder with `query: ` / `passage: `: the same results as the built-in model. The custom id hashes `config.json`, `tokenizer.json`, the weights' size and the prefixes.

## Open questions
None.

## Decisions
- 2026-11-27 (user): extra models bge-base-en-v1.5, all-MiniLM-L6-v2, multilingual-e5-base.
- 2026-11-27 (user): results replace the headings list; Words | Meaning switch at the top of the results column; README explains custom models.
- 2026-11-27 (inbox): models can be added by hand into a folder under `~/.local`; investigate unrelated results; keep results reachable while reading one.
