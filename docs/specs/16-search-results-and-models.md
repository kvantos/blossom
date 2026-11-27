# S16 Search by meaning: relevance, results view, more models

Status: **Agreed** (from inbox, 2026-11-27). Builds on [S09](09-search.md).

## Goal
Search by meaning finds what you meant and leaves out what's unrelated. You can go back and forth between the results and the notes, and use models other than the two built in.

## Requirements
### Relevance
- R1 Find out why searching `diagram` by meaning lists unrelated TODOs, and write down the cause here (see Design).
- R2 Results below a relevance cut-off aren't shown. The cut-off is set per model (see Design) and compared to the best result, so a query with no good match shows *"Nothing close in meaning to “diagram”"* instead of a list of unrelated notes.
- R3 Headings that contain the query's words come before others of similar meaning (hybrid ranking), so searching `diagram` by meaning never ranks a heading with "diagram" in it below one without.
- R4 A test set from the fixtures (query → headings that must and must not show) runs with the real model in the ignored tests, and with the test embedder for the ranking logic.

### Results stay at hand
- R5 *(user, 2026-11-27)* While searching, the results **take the place of the headings list** (the middle column); the sidebar keeps the files. Clicking a result shows that heading in the reading pane on the right, with the result highlighted; clicking another result shows that one. So you can go down the list and look inside each without losing it. ↑/↓ move through the results and show each one.
- R6 Clicking a file in the sidebar leaves search and shows that file's headings again (the user's original note). Esc in the results, or ✕ in their header, does the same for the file that was open. Clicking the search field again brings back the last query and its results.
- R7 *(user, 2026-11-27)* The column's header reads `Results for “diagram”` with a two-way switch **Words | Meaning** at its right end, then ✕. It sits on top of the list it changes, where the eye already is, and replaces the toggle in the top bar. The search field stays in the top bar.

### More models
- R8 A model can be installed by hand: Settings → Search → **Install from folder…** takes a folder with `config.json`, `tokenizer.json` and `model.safetensors`, checks them (sizes and SHA-256 for a known model), and copies them to `~/.local/share/blossom/models/<id>/` (macOS: `~/Library/Application Support/blossom/models/<id>/`). Copying the files there by hand also works; the Settings page shows the exact folder name and the files it expects, with a "Show folder" button.
- R9 More known models, all BERT-family sentence encoders that the current candle code runs unchanged, pinned by revision and SHA-256 like the two now: English `bge-base-en-v1.5` (better, 768 dims, ~440 MB) and `all-MiniLM-L6-v2` (small and fast, ~90 MB); multilingual `multilingual-e5-base` (~1.1 GB). *(user, 2026-11-27)*
- R10 **Custom model**: any BERT-architecture sentence-transformers folder (has `config.json` with `"model_type": "bert"`, `tokenizer.json`, `model.safetensors`, optional `1_Pooling/config.json` for CLS or mean pooling), set in config as `[semantic] model = "custom"`, `custom_path = "…"`, `query_prefix`, `passage_prefix`. Not checked by hash (it's the user's own); its id comes from the files' hash, so changing it re-embeds.
- R11 The server option stays for everything else (Ollama, LM Studio, llama.cpp server), and the Settings page says so: *"For other models, run them in Ollama and choose Server."*
- R12 *(user, 2026-11-27)* The README explains models step by step: which models are built in; how to install one by hand (the folder per system, the three files and where to download them, with `curl` lines for a known model); what a custom model must be (BERT-architecture sentence-transformers model in safetensors format: `config.json` with `"model_type": "bert"`, `tokenizer.json`, `model.safetensors`, optional `1_Pooling/config.json`; how to tell from the Hugging Face page, with an example such as `sentence-transformers/all-mpnet-base-v2` being MPNet and so *not* usable, but `BAAI/bge-small-en-v1.5` usable), the config lines, and the query/passage prefixes the model card asks for; and when to use the server option instead.

## Design
- R1, findings so far (2026-11-27): the user's config uses `multilingual` (e5-small). e5 models give cosine scores in a narrow band (roughly 0.75–0.90 for any two texts), and the current search always returns the top 50 with no cut-off, so a query with only one or two real matches fills the rest with whatever is least far, which looks random. bge has the same effect, weaker. One-word queries make it worse: e5's `query:` prefix with a single word has little to go on. The fix is R2 + R3; R1 stays open until the test set (R4) confirms it on the user's notes.
- R2 cut-off: keep results with `score ≥ best − margin` and `score ≥ floor`, with `(margin, floor)` from measurement per model (start: e5 `(0.04, 0.80)`, bge `(0.10, 0.55)`); custom and server models use the margin only.
- R3: rank = reciprocal rank fusion of the word ranking (`NoteIndex::search` on the same words) and the meaning ranking, `1/(60+r_words) + 1/(60+r_meaning)`, restricted to results that pass R2 or contain every word.
- R5–R7: the search screen becomes a mode of the middle column (`Middle::Outline | Results`); the reading pane shows the chosen result's heading, opened from its file as usual; the results list reuses `search.rs`'s rows.
- R8–R10: `model.rs` gets the new `Model` entries and a `Model::Custom { path }`; pooling read from `1_Pooling/config.json` (`pooling_mode_cls_token` / `pooling_mode_mean_tokens`).

## Tasks
- [ ] Measure scores on the fixtures and the user's notes with e5 and bge; write down the cause → R1
- [ ] Cut-off and "nothing close" message → R2
- [ ] Hybrid ranking → R3
- [ ] Relevance test set → R4
- [ ] Results in the middle column, reading pane beside them, back to the file's headings, switch placement → R5–R7
- [ ] Install from folder; folder hint and Show folder → R8
- [ ] More known models → R9
- [ ] Custom model → R10, R11
- [ ] README: built-in models, installing by hand, custom model format, server → R12

## Open questions
None.

## Decisions
- 2026-11-27 (user): extra models bge-base-en-v1.5, all-MiniLM-L6-v2, multilingual-e5-base.
- 2026-11-27 (user): results replace the headings list; Words | Meaning switch at the top of the results column; README explains custom models.
- 2026-11-27 (inbox): models can be added by hand into a folder under `~/.local`; investigate unrelated results; keep results reachable while reading one.
