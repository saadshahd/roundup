# Terminal snapshots keep history colours and main-screen rows

Module: `crates/terminal`. Ids: X9270. Work order: [#9270](https://github.com/saadshahd/roundup/issues/9270). Terms: Terminal (`GLOSSARY.md`). No contract, App seam command, Token, byte-limit or history-row-count changes.

## Checks on main

1. `crates/terminal/src/screen.rs`, `formatted_snapshot`: formats visible state via `Screen::state_formatted`, writes history rows via `Screen::rows` (dropping attributes), and skips history when `screen.alternate_screen()` is true.
2. `vendor/vt100-0.16.2/src/screen.rs`: `Screen::state_formatted` and `Screen::rows_formatted`.
3. `crates/terminal/src/lib.rs`: `SNAPSHOT_SCROLLBACK`, `SNAPSHOT_MAX_BYTES`, `SNAPSHOT_MAX_CELLS`, `SNAPSHOT_MAX_HISTORY_CELLS` (unchanged).

## Acceptance

**X9270 formatted_snapshot preserves history colours and main-screen rows across alternate-screen cuts.** Given a synthetic output stream with truecolour foreground and background (`38;2;…`, `48;2;…`), bold and default cells scrolled into history, followed by `ESC[?1049h`, `ESC[?25l`, `ESC[?2004h`, alternate-screen text, `ESC[?1049l` and further coloured lines (plus input modes `?1`, `?2004`, mouse mode and cursor visibility), when parser A reads the full stream and, for every chunk boundary `k`, parser B reads `formatted_snapshot` of a parser fed bytes up to `k` and then the bytes after `k`, then A and B hold equal cells (text, colours and attributes) on every visible row and every retained history row counted from the bottom (excluding rows dropped by the 1 MB budget), the same active buffer, the same normal-buffer rows while on the alternate screen, and the same input modes (`?1`, bracketed paste, mouse mode and cursor visibility). Test: `x9270_formatted_snapshot_matches_live_stream_at_every_chunk_boundary` in `crates/terminal/src/screen.rs` (starts no process).

**X9270b a snapshot cut inside an escape sequence or a UTF-8 character loses no byte.** A PTY read can end anywhere, so the Output log, and with it the parser behind `terminal.snapshot`, can stop inside a CSI, an OSC or a multi-byte character. Given a stream of a TUI frame (alternate screen, an OSC title, cursor moves, a truecolour run and box-drawing characters), when for every byte cut a fresh parser reads `formatted_snapshot` of the parser at that cut and then the bytes after it, then its screen equals the screen of a parser that read the whole stream. Without this, the bytes after the snapshot start mid-sequence: the App prints the tail of a cursor move as text, or shifts a row by one column, and a differential renderer such as Claude Code's leaves stale rows and broken table borders until its next full repaint. Test: `x9270b_snapshot_cut_inside_a_sequence_loses_no_byte` in `crates/terminal/src/screen.rs`.
