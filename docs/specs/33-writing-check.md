# S33 Spelling, grammar and style, through OfflineGloss

Status: **Done** (inbox `~/Notes/blossom.org`, 2026-12-29).

## Goal
Find mistakes in a note and fix them with a click. [OfflineGloss](https://github.com/kvantos/offlinegloss) does the checking; Blossom shows its findings. Blossom gets no checking library or grammar model of its own.

## Requirements
- R1 **Check** in the editor checks the section being edited, or the selection. Nothing is marked before it is pressed. Spelling and style come from OfflineGloss's instant check, without a model.
- R2 **Check grammar** is a separate button: it needs a language model and can take minutes. It runs in the background and can be cancelled; its findings join the others.
- R3 Spelling, grammar and style are marked in three different ways in the editor. A list beside the text gives each finding's words, reason and suggestions; choosing a finding selects its place.
- R4 A suggestion replaces the marked words, one undo step each. A grammar finding shows the sentence before and after. A finding whose words have been edited since is dropped, never applied to other text.
- R5 **Ignore** hides a finding until the next check. **Add to dictionary** adds the word to OfflineGloss's own list. **Other wordings** asks its model for up to three.
- R6 Settings → Writing: the `offlinegloss` program (found on PATH, or chosen), or a server's address and token. It shows what is ready: program, dictionary, model.
- R7 **Missing parts never break anything** (*user, 2026-12-29*): what is available is used, and what is absent is named with what to do ("Spelling wasn't checked: no English–English dictionary. Install it with `offlinegloss dict install wikt-en-en`"). Blossom installs nothing for OfflineGloss; the user does.
- R8 By default Blossom runs the command line program. With a server address it uses the REST API, and grammar findings appear as they arrive. The API can't add words, so **Add to dictionary** is hidden there.
- R9 The text goes only to that program or to the server the user entered. The token is never shown in messages or logs.
- R10 Categories Blossom doesn't know are shown as style, by their name, so newer OfflineGloss versions (Russian and Chinese, its spec 012) work without a new Blossom.

## Design
- `offlinegloss --json write check --format org`, text on standard input; `--ai --only grammar` for R2; `write wordings`, `write words add`.
- REST: `POST /v1/write/check` with `format: "org"`, `stream: true` for the model part. Both give the same JSON. Places count characters, not bytes.

## Tasks
- [x] Client: command line, JSON, missing parts → R1, R7, R9, R10
- [x] Client: REST, streaming → R8
- [x] Editor marks, list, fixes → R1, R3–R5
- [x] Grammar in the background → R2
- [x] Settings → Writing → R6

## Decisions
- 2026-12-29 (user): use OfflineGloss for spelling, grammar and style, by command line or REST; command line by default.
- 2026-12-29 (user): OfflineGloss is still in development. Use what is there, tell the user what is absent; they install models and set it up themselves.
- The list stands beside the text in a wide window and under it in a narrow one. **Check grammar** is in the list, so the toolbar has one button.
- The editor can't underline: spelling is red and bold, grammar violet and italic, style blue.
- Findings stay on their words while the text is edited, also those that arrive later from a long grammar check.
- The token is kept in the settings file and typed into a hidden field. Error messages about that file leave out a line with a token. The server's redirects aren't followed, so the text can't go elsewhere.
- Tried with OfflineGloss 0.1.0, program and server, without a dictionary or model: style and the messages about missing parts. Spelling, grammar and other wordings are tested against answers in its documented format; to be tried with a dictionary and a model installed.
