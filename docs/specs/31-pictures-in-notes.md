# S31 Pictures in notes: insert, read text, share

Status: **Done** (inbox `~/Notes/blossom.org`, 2026-12-29). Changes [S08](08-images-diagrams.md); uses the OCR of [S20](20-import-files-and-emails.md) R13.

## Goal
Add a picture to a note with a button, get its text when it's wanted, and pass the file on.

## Requirements
- R1 **Insert picture…** in the note's and the editor's toolbar opens the system's file picker (several files allowed). Each is copied to the attachments folder and linked, as a dropped file is (S08 R2). Pasting and dropping work as before.
- R2 A picture's right-click menu has **Read text**. It runs only when asked, in the background, with the engine chosen in Settings → Import. The text found opens in a panel with **Copy**, **Insert below** (after the picture's line) and **Close**.
- R3 Dates in that text are listed, each with **Scheduled** and **Deadline**, which set the heading's date. Nothing is set by itself.
- R4 No text found, OCR switched off, or a model that can't be downloaded is said in the message line.
- R5 A right click on a picture, or on a link to an attached file, offers **Open**, **Show in folder**, **Copy path**, and for bitmaps **Copy picture**. A missing file greys them out.

## Tasks
- [x] Insert picture… → R1
- [x] Picture and attachment menu → R5
- [x] Read text with its panel → R2, R4
- [x] Dates → R3

## Decisions
- 2026-12-29 (user): plan agreed.
- Dates are found in the usual written forms, English and Chinese. `3/4/2026` is offered both ways round. A date without a year is the next one to come. The time right after a date goes along.
- Inserted text can't turn into headings or keywords: a line's single star becomes a dash, more stars get a space in front.
- A click on a link to an attached file now opens it; until now it said links like that weren't supported.
- The size buttons moved from the note's toolbar to its title, to make room.
