# S15 Diagram editor: colours, grid, zoom, pan, text on the canvas

Status: **Draft** (from inbox, 2026-11-27). Builds on [S08](08-images-diagrams.md).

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

## Design
- R1: the tool buttons' icons use the button's text colour instead of the page text colour; the contrast test goes next to the theme contrast test (S10).
- R4: `draw.rs` already pans on wheel; add a `Pan { from }` drag state, entered on middle press, or left press with Space/Ctrl held (`keyboard::Modifiers` from the canvas event; Space tracked from key press/release while the canvas has the pointer). Cursor: `mouse::Interaction::Grab`/`Grabbing`. Ctrl+drag overrides any tool, Ctrl+wheel is unchanged.
- R5/R6: iced's canvas can't host a widget, so the editor box is a `text_editor` placed in a `stack` over the canvas at the element's screen position (converted with the view's zoom and offset), styled transparent with the element's font and size. Finishing writes the text into the element (`version`/`updated` bumped as in S08).
- R7: detect `|md … |` (trimmed text; the markers aren't drawn), then a small parser for the forms listed; the canvas draws runs with the matching font weight/style; the SVG uses `<tspan font-weight="bold">` etc. Text without the markers takes the existing plain path, unchanged.

## Tasks
- [ ] Icon contrast fix and test → R1
- [ ] Snap to grid toggle with icon and grid dots → R2
- [ ] Zoom group, menu and shortcuts → R3
- [ ] Middle-drag, Space+drag, Ctrl/Cmd+drag panning, hand cursor → R4
- [ ] On-canvas text box: new text, edit text, labels → R5, R6
- [ ] Markdown in `|md … |` blocks → R7

## Open questions
1. Ctrl+drag pans as asked. The Haiku guidelines advise against modifier+drag because people find it hard, so Space+drag and middle-drag are offered too. Keep all three? (No answer yet; building all three unless the user says otherwise.)

## Decisions
- 2026-11-27 (inbox): readable icons; snap to grid; rename Fit; Ctrl/Cmd+drag pans with a hand cursor; text typed directly on the canvas, finished by clicking elsewhere; editing existing text; Markdown in text (asked, see question 1).
