# S36 Local models through llama.cpp, Gemma 4, clearer summaries

Status: **Done**, released in 0.6.3 (agreed by the user, 2026-12-30). Changes [S00](00-foundations.md), [S20](20-import-files-and-emails.md) and [S26](26-small-fixes-2026-12-29.md); [S35](35-answers-from-notes.md) builds on it.

## Goal
Summaries and answers come faster, can use a graphics card, and can use Gemma 4. An imported email or document says at a glance what it is about, what matters and what there is to do, and where the original text starts.

## Requirements
### The engine
- R1 The built-in summary and answer models run in llama.cpp, not candle. (Search by meaning and reading scans stay as they are.) It comes with Blossom's packages; nothing to install or set up.
- R2 It runs as a program of its own, so a fault in it, or a model too big for the memory, never takes Blossom and unsaved text with it. It listens on this computer only, behind a key made for each start, never uses the internet, and ends when Blossom ends, also when Blossom is killed. It is let go after 5 idle minutes (S20).
- R3 A graphics card is used by itself when it is likely faster: a separate card on Linux (through Vulkan), Apple Silicon (Metal). Graphics built into a laptop's processor aren't, since they were 3.5 times slower than the processor on the user's. **Settings → Import → Graphics card**: Automatic, Always, Never.
- R4 Where the package has no llama.cpp (another processor, a build from source without it), a `llama-server` on PATH is used; without one the message says so and that a server (Ollama) works too.

### The models
- R5 **Gemma 4 E2B** joins SmolLM3 and LFM2 for summaries and answers: 3.1 GB, Apache-2.0, over 100 languages. It is the default. With no model chosen and only SmolLM3 already downloaded, SmolLM3 goes on being used: an update never asks for another download.
- R6 A model is one file now: the GGUF file holds its tokenizer. "Install from folder…" needs only that file; a folder with the old two still works, and a model already downloaded stays.

### The summary
- R7 A summary answers: what is it all about, who is it from, and what was decided or concluded. Then **Key points** as a list (amounts, dates, decisions; at most 6), and **Action items** as checkboxes with who and by when, when the text has any. No heading for a part that is empty; nothing made up to fill one.
- R8 A line (Org's `-----`) stands between the summary and the original text, so it is clear where Blossom's words end and the email starts. No line when nothing follows.
- R9 The form is the same every time: the model can only write in it (a grammar), and greedy decoding stays (S20 R15). A server that doesn't know grammars is asked for the same form, and what it answers is read forgivingly.
- R10 Summaries stay in the document's language; the labels are English like the rest of Blossom.

### Example
```org
* Crosswalk file for 2027                                     :work:data:
:PROPERTIES:
:FROM:     Anna Berg <anna@example.com>
:TO:       Sergey
:DATE:     [2026-12-28 Mon 09:12]
…
:END:
*Summary:* Anna sums up Monday's meeting on the crosswalk table. The team
settled on four columns and moves the load to January.

*Key points*
- Columns: source code, target code, valid from, owner
- The 2025 file is loaded first

*Action items*
- [ ] Sergey: send the mapping rules by 8 January

-----

Hi Sergey, …
```

## Design
- **llama.cpp**: its official builds (MIT), pinned by version and SHA-256 like the models, put into the packages by `scripts/llama.sh`: `lib/blossom/llama/` on Linux, `Contents/Resources/llama/` on macOS. Linux x86_64 (Vulkan build; runs with glibc 2.34, picks the code for the processor when it starts, and leaves Vulkan out when the computer has none) and macOS arm64 (needs macOS 13.3). There is none for Intel Macs, so the release builds that one from the same version's source, for the processor only. Needs `libgomp1` and `libssl3` on Debian. On macOS the server is linked to every library of the build, `libggml-rpc` too, which is only a plug-in on Linux.
  - *Not linked into Blossom* (the `llama-cpp-2` crate): the try-out build took over 10 minutes with other work running, needs clang and CMake everywhere, and a failed check inside llama.cpp ends the whole program.
- `llama.rs` starts `llama-server` with `--host 127.0.0.1`, a free port, `LLAMA_API_KEY`, `--offline --no-ui --reasoning off -np 1 -c 4096`, and `--device none` without a graphics card. A small `sh` around it waits on a pipe from Blossom and stops the server when the pipe closes.
- Which card (R3): Linux `/sys/bus/pci/devices`: NVIDIA; AMD with 4 GB or more of its own memory; Intel anywhere but at `00:02.0`. macOS: `aarch64`.
- `[import] graphics = "auto" | "on" | "off"`.
- Speed on the user's laptop, one question with six passages: SmolLM3 in candle 71 s, in llama.cpp about 37 s; Gemma 4 E2B 13 s.

- Small models mix up who is asked: Gemma told the sender to sign the contract they had sent, and wrote English summaries of Russian and Chinese letters. So the prompt names the email's sender and reader (when there is one reader), and the language when its letters tell.
- Action items on the 12 test documents: Gemma 4 named the right person each time in the emails. SmolLM3 told a guest to book a room already booked and the building's manager to store water; LFM2 told the sender to sign, and made up tasks for the booking and the rules. One more reason for the default.

## Tasks
- [x] `llama.rs`: find, start, ask, stop → R1, R2, R4 (tests `llama::tests`; `summaries_from_a_real_model` with `BLOSSOM_SUMMARY_GGUF`)
- [x] Graphics card choice and setting → R3 (`graphics::tests`)
- [x] Gemma 4 E2B; one file per model → R5, R6
- [x] Summary form, grammar, reading it, layout with the line → R7–R10 (`summary::tests`, `with_summary`)
- [x] Packages: tar.gz, deb, AppImage, Arch, both dmg → R1 (the release workflow starts llama.cpp from the deb, the Arch package and on Apple Silicon; the Intel one was only looked into)
- [x] README, metainfo

## Decisions
- 2026-12-30 (user): llama.cpp for the answer model; Gemma 4 for summaries and answers; summary apart from the original text, key points as a list, action items when there are any, conclusions; all of it in 0.6.3.
- 2026-12-30 (user): Gemma 4 is the default for new installs, after the try-out (faster, and better answers).
