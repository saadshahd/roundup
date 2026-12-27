# One Terminal engine

Module: `crates/terminal` (`view`), `crates/rupd`, `crates/contracts`, `apps/desktop/src/terminal`. Ids: every `OE` heading in this file.

The Daemon holds each Terminal once, in `libghostty-vt`. A screen that shows a Terminal gets a **Terminal view**: the rows it can see, sent as paint bytes, and nothing else. xterm.js paints those rows and reads keys; it keeps no scrollback and decides nothing about the screen. Today's three engines (xterm.js with its scrollback, `vt100` in the Daemon, the GPU Terminal) stay in place until OE12 and OE13 pass, then one PR removes them. Decision and options: `docs/adr/0040-one-terminal-engine.md`.

Principles (policy): P17 rule 4 gates the per-chunk path and rule 5 the echo of a key; OE2 and OE12 observe them. P11's Gate (input, scrollback and unsent text survive) is OE5, OE6 and OE8.

## The wire

- `terminal.output` with `view: true` starts a view. Its frames are the frames of the Output stream (handle, offset, bytes); the first one starts at offset 0 and paints the whole screen, so no `terminal.snapshot` call precedes it. With `line`, that first frame has `line` on top, for a Terminal that was left scrolled up. A view has no gap: a slow reader gets fewer, later frames, each one correct.
- A frame is `ESC[?2026h`, the header, text a program copied (`ESC]52;c;<base64>BEL`, once per copy and per view), changed modes, changed rows, the cursor (its place also while it is hidden, for composed text), `ESC[?2026l`. The header is `ESC]7502;<cols>;<rows>;<first>;<top>;<end>;<alt>;<joined>;<turns>BEL`: the size, the oldest line kept, the line on the top row, the line after the last, `1` on the alternate screen, `1` when the top row continues a kept row above it, and a number that changes when `terminal.turns` would answer something else. Lines count from the Terminal's start and never renumber when old ones are dropped.
- `terminal.scroll {id, line}` moves this connection's view so `line` is on top; `line: null` follows the output again.
- `terminal.text {id, from, to}` reads the text between two places (`{line, col}`), as a copy of that selection would.
- `terminal.turns {id}` lists the kept turns of a shell that marks them (`ESC]133`), oldest first: `{first, last, exit, cwd, command}` in the same line numbers, both ends included; `last` is `null` while the command runs. A line dropped from scrollback takes the turn that starts on it along without a new number, so a view leaves out turns before `<first>`.

**OE1 a view paints the Terminal's own screen.** Given any program output and any sequence of sizes, when a view's frames are written to an empty xterm of the same size, then its cells, colours, styles, wide and joined characters, wrapped rows, links, cursor and modes equal the Daemon's screen after every frame. Observer: `crates/terminal/tests/scenarios/view.rs` (`oe1_*`), which plays frames into a second `libghostty-vt` and compares; `apps/desktop/src/terminal/oe1_*.test.ts` does the same with xterm.

**OE2 a flood sends few frames and a key's echo waits for none.** Given a quiet Terminal, when it prints, then its frame leaves at once; given output that never stops, then a view sends at most one frame in 8 ms, and the last frame sent after it stops shows the final screen. Observer: `oe2_*` in `view.rs`.

**OE3 a hidden Terminal costs the App nothing.** Given a Terminal no Pane shows, when it prints, then the Daemon sends the App no frame for it, and the App holds no rows of it. Given a Pane that goes from one Terminal to the next, then one painter serves both, Terminals shown together hand on all of theirs, a painter no Terminal takes for 2 s is freed, and the next shows no row, selection, mode, key or late frame of the last. Given a Terminal nothing reads, when it prints, then the Daemon sends `terminal.printed {id}` once and `terminal.list` gives it `printed: true`, until anything reads its output or view again. Observer: `oe3_*` over `screens.ts`, `Pane.tsx`, `view.rs` and `stream.rs`.

**OE4 showing a Terminal takes one request and one frame.** Given a Terminal with 10,000 lines of scrollback, when a Pane shows it, then the first frame carries its whole screen and no scrollback, and typing, scrolling and links act on that Terminal from that frame on. A frame is on the painter in the turn it arrives, a Pane or bubble that kept its size and type is not measured again, also when the painter was elsewhere in between, and the Terminal the user leaves is not drawn again. Observer: `oe4_*`.

A Terminal shown lately shows its **kept frame** in the turn the user chooses it:
- The App keeps the last frame it drew of a Terminal, with the stamp the Daemon gave that screen, and asks for the view `since` that stamp. The kept frames together stay under a fixed number of bytes; the one shown longest ago goes first.
- If the screen is still the one stamped, the Daemon says so and sends no row: the kept frame is the screen. If not, its first frame is a whole one and replaces the kept frame at once. Old and new rows never show together.
- A kept frame is dropped when the size, font, theme or Daemon connection it was drawn under is no longer the present one. The switch then waits for the live frame.
- Keys go to the Terminal from the first moment. Copy, links, Find and selection wait until the Daemon has answered.
- A stamp of one Daemon never matches in another, so a Daemon that restarted always sends a whole frame.

**OE5 scrolling reaches every kept line.** Given a view, when the user scrolls by wheel, scrollbar, key or Find, then the rows are the Daemon's lines at that place; output that arrives meanwhile leaves them still; a program that reads the mouse gets the wheel instead. Observer: `oe5_*`.

**OE6 a selection keeps its text.** Given a selection, when output scrolls it, it leaves the screen, or the user drags past an edge, then it stays on the same text, and a copy gives all of it, wrapped rows joined, as today. Observer: `oe6_*`.

**OE7 links open as today.** Given a printed address, a path or an OSC 8 link, shown whole or wrapped over rows, when the user clicks it with the link key, then the same target opens as with today's engine. Observer: `oe7_*`.

**OE8 typing is unchanged.** Given a Pane on a view, when the user types, composes accented or Asian text, pastes or presses an editing key, then the program receives the bytes it receives today, in every keyboard and mouse mode a program can set. Observer: `oe8_*`.

**OE9 pictures show where the program put them.** Given a program that prints a picture, when its rows are on screen, at any scroll place, then the picture shows on those rows. Observer: `oe9_*`.

**OE10 every screen that shows a Terminal uses a view.** Given the setting on, when a Terminal shows in a Door, a Project Pane, a bubble, a second window or the phone page, then it starts a view and no other output subscription. Observer: `oe10_*`.

**OE11 one switch, off by default.** Given a build with both, when `roundup.oneEngine` is `1` in `localStorage` or the App setting is on, then new Panes use a view; when off, nothing in this file changes any screen. Observer: `oe11_*`.

**OE12 the numbers.** Given 10 real Agents running 30 minutes with one shown, on the owner's Mac, then the App and its web view hold at most 300 MB together, a switch between Agents takes at most 16 ms p95 to its paint, and a key's echo at most 16 ms p95 while another Terminal floods. A switch ends when the first frame of the chosen Terminal is drawn, also when its program has printed nothing (`oe12_a_switch_ends_*`). Observer: `just perf-keystroke`, `just perf-keystroke --flood`, `footprint` as in FP11555d.

**OE13 recordings match.** Given recordings of real sessions that no builder has seen, played at several sizes through today's engine and this one, then screen, cursor and scrollback are equal, or a judge who built neither has explained each difference. Observer: the holder's report; the recordings stay out of this repo.

## The way to the page

A Page stream carries a Terminal's output, a view's frames, the Daemon's events and its action requests from the App to one window. The page asks for a batch and the App answers when messages wait, so nothing is evaluated as a script. One-off notices still use a Tauri `Channel` or event.

**OE14 a message costs the page no script.** Given a window subscribed to a Page stream, when messages arrive, then the page hears each one once and in order, however often it repeats a read; when it does not read, then the sender waits at 64 messages; when the subscription ends, the window closes or reloads, or the Daemon exits, then both sides free all they held for it; a read that fails is written to the App log; and no other window can read it. Observer: `oe14_*` in `apps/desktop/src-tauri` and `apps/desktop/src/app`; `footprint` of the web view before, during and 30 s after 80,000 messages of 800 bytes on a Mac.
