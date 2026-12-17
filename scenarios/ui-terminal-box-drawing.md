# Terminal box drawing

Work Issue: #10454. Journey stage: Understand — read an Agent's Terminal output, such as a Claude Code table. Module: `apps/desktop` (Terminal rendering). Terms: Terminal, Agent (`GLOSSARY.md`). U10454 changes no contract, RPC method, App seam command, Token or domain term.

Owner's report: the horizontal runs (─ ━ ═) of a Claude Code table draw nothing in a Terminal, while the corners, junctions and │ bars show; resizing the Terminal redraws the table correctly. The class is every glyph of U+2500–U+257F (box drawing) and U+2580–U+259F (block elements).

**U10454a box-drawing and block-element text drawn before the font is ready draws every glyph.** Given a Terminal on the WebGL renderer whose output holds U+2500–U+259F, one run per row, written before the Terminal font finishes loading, when the font becomes ready and the Terminal repaints, with no resize, then every cell of every run holds ink of the foreground colour on the background: no glyph of the class is missing, whatever its place in a run. Test: `terminal/u10454_browser.test.ts::u10454a_box_drawing_written_before_the_font_is_ready_draws_every_cell`, next to `u7640_browser.test.ts`, in a mounted Terminal on the WebGL renderer (not `renderer=dom`), writing the rows before `document.fonts.ready` resolves and reading each cell's pixels from the canvas as U7640a does.

**U10454b a resize leaves the same pixels.** Given U10454a's Terminal after its font is ready, when the Terminal is resized and repainted, then each cell of the class holds the same ink as before the resize. Test: the same file's `u10454b_a_resize_paints_the_same_box_drawing_pixels`, comparing the canvas pixels of each cell before and after the resize.
