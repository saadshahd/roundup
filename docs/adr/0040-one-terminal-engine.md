# The Daemon holds each Terminal once and the App paints what it shows

Status: Proposed. The owner's brief of 2026-12-26 asks for one engine; the final checks (OE12, OE13) accept or refuse this one.

## Decision

`libghostty-vt` in the Daemon is the one engine. It parses each program's output once and holds the screen, the scrollback and the modes. A Pane asks for a Terminal view: the rows it shows, as paint bytes. xterm.js paints them and encodes keys, with a scrollback of 0. A hidden Terminal has no view.

## Considered

- **xterm.js as the painter (picked).** It already draws ligatures, Arabic runs, wide characters and pictures, composes text, and encodes keys. Its parser and its screen stay in the page, so the App still parses, but only rows that changed and only on screen. mosh and tmux work this way.
- **A new painter on a canvas, fed cells.** No second parser. It would need our own shaping, composition window, selection and key encoding, which the brief names as the hardest part.
- **`libghostty-vt` as WebAssembly in the web view.** The same screen rules, but each Terminal would be held twice again.
- **The GPU Terminal for every screen.** The App held 417 MB of drawing surfaces for 10 Terminals (#11555), and the phone page cannot use it.
- **`vt100` in the Daemon with the same views.** It passes fewer of the published terminal tests, needs our patches, and has no links, wrapped-row or picture queries.

## Consequences

`rupd` links `libghostty-vt`, which `tools/ghostty-vt/audit.py` refuses today; the change lands with the switch-over. Scrolling, long selections, Find and turn marks become calls to the Daemon on this Mac. Two parsers remain (Daemon, painter), and OE1 is the proof that they agree.

The library carries three small patches of ours, in `tools/ghostty-vt/patches/`, because the Daemon's screen must equal today's and nothing outside the library can set a character's width, keep a dropped code point or unmark a wrapped row: a flag takes two cells, U+FE0E and U+FE0F are kept, and erasing a row ends the wrap above it. A new pinned commit must still take them or already hold the repair. The GPU Terminal loads the same library and gets the same three changes.
