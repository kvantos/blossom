# S15 Diagram editor: colours, grid, zoom, pan, text on the canvas

Status: **Done; review fixes open** (from inbox, 2026-11-27; built 2026-11-28). Builds on [S08](08-images-diagrams.md).

## Goal
The diagram editor is readable in every theme and works like other drawing tools: text typed on the canvas, panning by dragging, a visible grid.

## Requirements
- R1 Tool icons and labels are readable in every theme: a test checks each theme's icon-on-button contrast is at least 3:1 for icons and 4.5:1 for labels, in normal, hovered and chosen states. (Seen with Solarized Light: dark gray icons on a gray button.)
- R2 Snapping is shown and named clearly: the "Snap: on/off" button becomes a **Snap to grid** toggle with a grid icon, and while it is on the canvas shows faint grid dots every 10 units (every 50 when zoomed out so far that dots would be closer than 8 px).
- R3 "Fit" becomes a zoom group: `−` / `100 %` / `+`; clicking the percentage opens a small menu with **Zoom to fit drawing**, **Zoom to 100 %**. Ctrl/Cmd+0 zooms to fit, Ctrl/Cmd+1 to 100 %, Ctrl/Cmd+= and Ctrl/Cmd+- step.
- R4 Panning: drag with the middle mouse button, **or** hold Space and drag, **or** hold Ctrl (Cmd on macOS) and drag with the left button. While Space or Ctrl/Cmd is held over the canvas the pointer is an open hand, and a closed hand while dragging. The wheel keeps scrolling (Shift for sideways) and Ctrl/Cmd+wheel keeps zooming.
- R5 Text tool: clicking the canvas opens a text box **right there**, at the size, font and colour it will have. Typing shows on the canvas; clicking elsewhere or Esc finishes it (empty text adds nothing); Enter adds a line, Ctrl/Cmd+Enter finishes. The text field in the toolbar goes.
- R6 Existing text is edited by double-clicking it (or selecting it and pressing Enter): the same on-canvas box opens with its text. Double-clicking a shape with a label edits the label, or adds one if it has none (Excalidraw's `containerId`, already kept by S08).
- R7 *(user, 2026-11-27)* Markdown only inside an explicit block, as d2 does: a text element whose text starts with `|md` and ends with `|` is Markdown; anything else is plain text, drawn exactly as typed. Inside the block: `**bold**`, `*italic*`, `` `code` ``, `# heading` lines and `- ` bullets. Blossom draws it formatted on the canvas and in the SVG; the `.excalidraw` source keeps the text as typed (Excalidraw shows it raw, since its text elements have one font, size and colour each, so there is no other way to mix styles). Example: `|md **Server** handles \`/api\`|`.

### From the UX review (2026-11-28, [review](../reviews/2026-11-28-ux.md))
- R8 *(UX review F12)* The editor starts on the Select tool.
- R9 *(UX review F13)* Undo, Redo and Delete are icon buttons with names under them, as in the note's toolbar.
- R10 *(UX review F14)* Colour dots have hints with the colour's name; the chosen one has a check mark.

## Design
- R1: the tool buttons' icons use the button's text colour instead of the page text colour; the contrast test goes next to the theme contrast test (S10).
- R4: `draw.rs` already pans on wheel; add a `Pan { from }` drag state, entered on middle press, or left press with Space/Ctrl held (`keyboard::Modifiers` from the canvas event; Space tracked from key press/release while the canvas has the pointer). Cursor: `mouse::Interaction::Grab`/`Grabbing`. Ctrl+drag overrides any tool, Ctrl+wheel is unchanged.
- R5/R6: iced's canvas can't host a widget, so the editor box is a `text_editor` placed in a `stack` over the canvas at the element's screen position (converted with the view's zoom and offset), styled transparent with the element's font and size. Finishing writes the text into the element (`version`/`updated` bumped as in S08).
- R7: detect `|md … |` (trimmed text; the markers aren't drawn), then a small parser for the forms listed; the canvas draws runs with the matching font weight/style; the SVG uses `<tspan font-weight="bold">` etc. Text without the markers takes the existing plain path, unchanged.

## Tasks
- [x] Unchosen tool buttons are plain (text colour on the page), the chosen one the accent colour; contrast test `style::tests::tool_buttons_are_readable` → R1
- [x] Snap to grid toggle with a grid icon; dots every 10 units, every 50 when closer than 8 px, none below that → R2
- [x] Zoom group − / % / +, the % opens Zoom to fit drawing / Zoom to 100 %; Ctrl/Cmd+0, +1, =, - → R3
- [x] Middle-drag, Space+drag, Ctrl/Cmd+drag pan; open hand while Space or Ctrl/Cmd is held, closed while dragging → R4
- [x] On-canvas text box: Text tool click (new, or an existing text), double-click a text or shape (label), Enter on the selection; Esc, Ctrl/Cmd+Enter or a click elsewhere finishes; empty text adds nothing or removes the text → R5, R6
- [x] Markdown in `|md … |` blocks on the canvas and in the SVG (`md.rs`) → R7
- [x] Tests: `draw::tests::{text_is_typed_on_the_canvas, zoom_to_fit_and_back}`, `md::tests`, `excalidraw::tests::markdown_blocks_become_styled_svg`, the contrast test; checked by screenshot (light and dark) and by the generated SVG.
- [x] UX review fixes (2026-11-28) → R8
- [ ] UX review fixes → R9, R10

## As built (2026-11-28)
- The grid dots existed already but every 20 units; now every 10 as the spec says. "Fit" used to only reset the zoom; Zoom to fit now fits the drawing into the canvas (never above 100 %), using the canvas size remembered at the last draw.
- The text box is a `text_editor` in a layer over the canvas, at the text's place and size, on a light background with a blue frame so it reads on any drawing. While it is open the app's diagram keys (Delete, undo) are left to it. Labels are made the Excalidraw way: the text gets `containerId`, `textAlign: center`, `verticalAlign: middle`, and the shape lists it in `boundElements` as `text`; labels are re-centred when their text changes.
- Markdown runs are measured with the canvas's own fonts for drawing; an element's stored width and height use the usual estimate. In the SVG each line is a `<text>` with `<tspan>`s, so viewers lay the runs out themselves.
- Panning with Ctrl+drag is kept as asked; Space+drag and middle-drag are there too, as the Haiku guidelines advise against modifier-drag as the only way.

## Open questions
None (all three ways to pan were built; say if one should go).

## Decisions
- 2026-11-27 (inbox): readable icons; snap to grid; rename Fit; Ctrl/Cmd+drag pans with a hand cursor; text typed directly on the canvas, finished by clicking elsewhere; editing existing text; Markdown in text (asked, see question 1).
