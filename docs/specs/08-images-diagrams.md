# S08 Images and diagrams

Status: **Done; review fixes open** (0.1.0–0.3.0). Follow-up work: [S15](15-diagram-editor.md).

## Goal
Show linked images inline, attach pasted or dropped files, and draw diagrams that stay readable everywhere (Excalidraw source + generated SVG).

## Requirements
- R1 A link to a local image without a description shows the image inline.
- R2 Pasting or dropping a file attaches it to the open note and links it.
- R3 Diagrams are stored as `x.excalidraw` + `x.svg`; notes link the `.svg`; other Excalidraw tools can edit the source and Blossom keeps what it doesn't understand.
- R4 The canvas draws, selects, moves, deletes, undoes, snaps, pans and zooms.

### From the UX review (2026-11-28, [review](../reviews/2026-11-28-ux.md))
- R5 *(UX review F21)* In dark themes an inline diagram sits in a rounded frame with a margin in the theme's colour, so it isn't a bare white block (the files stay white).

## Tasks
- [x] Inline `[[file:…png|jpg|svg]]` in read view.
- [x] Paste/drag image → attachments folder + link.
- [x] Diagram canvas (pen, line, arrow, rect, ellipse, text, select/move, delete, undo, snap); SVG with JSON `<metadata>`.

- [x] Diagram editor: an icon beside each tool's name (user 2026-11-27).
- [ ] UX review fix → R5

## Design

- Inline images follow org (and Bloom's `ParagraphImages`): a link without a description to a local png/jpg/jpeg/gif/webp/bmp/svg (`file:x`, `./x`, `/x`, `~/x`; `::search` dropped) becomes `render::Block::Image`, splitting its paragraph. Links with a description, and remote images, stay links. Each image has a caption with its path and an Open (or "Edit diagram" for SVG) button.
- The worker reads image bytes (`Request::LoadImage`, up to 64 MB); the app keeps them per open file (`OpenFile::pictures`) and shows "Missing image" for one that can't be read. Handles are made from bytes, so a re-saved diagram shows its new content.
- Attachments (`blossom_vault::attach`, names from Bloom's `AttachmentNames`): `notes/work.org`'s go in `notes/attachments/work/` (config `attachments` sets the folder name), with a safe, unique name; the link is relative to the org file. Not org-attach (`:ID:` folders, `attachment:` links); `.org`-only listing means attachments never show as notes.
- Dropping files on the window attaches them to the open file; Ctrl/Cmd+V attaches a clipboard image as `pasted-YYYYMMDD-HHMMSS.png` (via `arboard`, encoded with `image`), else pastes text in the editor as before. The link goes at the editor's cursor, or at the end of the selected heading's own text (`Document::append_line`, new).
- *Superseded the same week by the next note:* diagrams (`diagram.rs` model and SVG, `draw.rs` iced canvas editor): "Diagram…" in the read view starts one; "Edit diagram" under an SVG reopens it if it has Blossom metadata (`<metadata><blossom-diagram xmlns="urn:blossom:diagram">{"version":1,"shapes":[…]}</blossom-diagram></metadata>`). Shapes are pen, line, arrow, rectangle, ellipse and text, five colours, 10 px snap (on by default), select and drag to move, Delete, Ctrl/Cmd+Z/Y. The canvas and the saved file are white, so drawings read the same in Emacs and in dark mode. Saved as `diagram-YYYYMMDD-HHMMSS.svg` in the attachments folder; re-saving overwrites in place (only inside the vault). The SVG is cropped to the drawing plus a 16 px margin, and the JSON uses the SVG's coordinates.
- Diagrams, revised (section 0): `excalidraw.rs` reads and writes Excalidraw scenes; `draw.rs` edits them. Each element keeps its JSON as read and is written back unchanged unless Blossom changed it (then its fields, `version`, `versionNonce` and `updated` are updated); unknown fields, `appState` and `files` are kept, and `serde_json`'s `preserve_order` keeps key order. Drawn: rectangle (rounded per `roundness`), ellipse, diamond, line, arrow (arrow/triangle heads), freedraw, text (multi-line, alignment, font family 3 as monospace, the rest sans-serif), with stroke colour, width, dashed/dotted, background fill (hatched fills as a light solid), opacity and rotation. Other types (image, frame, embeds) are kept and shown as a labelled dashed box. Blossom's look is clean, not Excalidraw's hand-drawn one; new elements get `roughness: 0` so Excalidraw draws them the same. Arrows bind as in Excalidraw (`startBinding`/`endBinding` on the arrow, `boundElements` on the shape): drawing an arrow from or to a shape binds it, moving the shape re-aims the bound end at its centre and stops it `gap` outside the outline (`focus` 0; an arrow's label moves with its middle), dragging the arrow off a shape unbinds it, and deleting either side clears the links. Elbow arrows only have their bound end moved with the shape; Excalidraw re-routes them when it next edits them. A label (`containerId`) moves and deletes with its shape. Rotated text works on the canvas too: iced draws text in a rotated frame as glyph outlines.
- Files: "Diagram…" saves `diagram-YYYYMMDD-HHMMSS.excalidraw` then `.svg` (one free stem, `Vault::attach_set`) and links the `.svg`. "Edit diagram" opens `x.excalidraw` beside `x.svg`; saving writes the source (refused if it changed since it was opened) and then regenerates the SVG. When the worker loads an `.svg` whose source is newer, or the SVG is missing, it regenerates the SVG first (inside the vault; outside it is only shown). Hand edits to a generated SVG are lost on the next regeneration. An SVG from the first Phase 6 format (shapes in `<metadata>`) gets its `.excalidraw` written on first edit; other SVGs without a source can't be edited.
- Canvas: tools select, pen, line, arrow, rectangle, ellipse, diamond, text; five colours (Excalidraw's palette); 10-unit snap; Delete; Ctrl/Cmd+Z/Y; wheel pans (Shift for sideways), Ctrl/Cmd+wheel zooms around the pointer, Fit resets.
- New dependencies: iced features `canvas`, `image`, `svg`; `arboard` 3.7 (`image-data`, `wayland-data-control`); `image` 0.25 (png only; the same version iced uses).
- Screenshot hook: `BLOSSOM_SCREENSHOT_DIAGRAM=<link path>` opens that diagram.

- Diagram tool icons (`icons.rs`): 24×24 outline SVGs in the text colour (the chosen tool's in the button's text colour). Screenshot hook: `BLOSSOM_SCREENSHOT_DIAGRAM=new` opens a blank diagram.

- [x] Diagram SVGs: characters XML forbids (e.g. `\0`, `\u{1}`) are dropped instead of making the file unreadable; negative widths/heights (other tools) extend left/up for drawing and hit-testing; non-finite numbers become 0 and leave the drawing's box alone; elements without a `type` are kept and written back; the canvas reads `#rgb`, `#rrggbbaa`, `transparent` and CSS's basic colour names.
