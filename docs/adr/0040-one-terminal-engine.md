# The GPU Terminal is the one engine on the Mac

Status: Accepted by the owner on 2026-12-27. The default changes and xterm.js leaves the Mac build only after the brief's final check: held-back recordings match, and one measured run on the owner's Mac meets the speed and memory targets.

## Decision

Every Terminal in the Mac App runs on the GPU Terminal: `libghostty-vt` holds the screen, and our `wgpu` renderer draws it on a Metal surface under the web view. Work goes into its faults, then it becomes the default, then the xterm.js Terminal leaves the Mac build. The Daemon moves from `vt100` to `libghostty-vt` after that, so one set of screen rules remains.

The phone page runs in a browser, where the Metal surface cannot. It keeps xterm.js.

## Considered

- **The GPU Terminal (picked).** It exists, and it types faster: 14 to 16 ms p95 from key to frame, against 23 to 26 ms for xterm.js on the same hosted Mac.
- **xterm.js as a painter for rows the Daemon sends.** We built it and stopped. It switched Agents faster than the other two and typed in 19 to 20 ms, but it was a third engine beside one that needed repair.
- **xterm.js everywhere.** One Terminal costs the web view a parser, a screen and a canvas, which is the memory the brief asks us to drop.
- **Zed's GPUI.** It draws a whole App, not a surface under a web view. We would keep our own terminal drawing either way.

## Consequences

Until the default changes, a fault in the GPU Terminal is fixed there and never answered with a switch to another engine. `libghostty-vt` carries our patches in `tools/ghostty-vt/patches/`, so its screen equals today's; a new pinned commit must take them or already hold the repair.
