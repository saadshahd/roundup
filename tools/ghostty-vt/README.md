# libghostty-vt packaging

Pinned packaging for the `libghostty-vt` terminal-state library: one manifest,
a reproducible build script, a checksum-verified fetch helper and an exact
release-size and linking audit. Everything here is keyed off `manifest.json`
and reads it; no script carries a second copy of a pin.

## What is pinned

- Ghostty commit `c390e717dcda5a6ea85895c5bb3de9b768de85f2` (libghostty-vt
  `1.1.1-dev`); Zig packages come from hash-pinned `deps.files.ghostty.org`
  URLs at that commit.
- Zig `0.17.1` (any 0.17.x is accepted by libghostty-vt; the download per host
  platform is checksum-pinned in the manifest).
- License MIT, vendored from the Ghostty checkout.
- Build flags `-Demit-lib-vt -Doptimize=ReleaseFast -Dsimd=true`.
- Per-target artifact SHA-256. `aarch64-apple-darwin` is populated from the
  verified local build; `x86_64-apple-darwin` and
  `x86_64-unknown-linux-gnu` are schema-ready with `status: "not-built"`.

## Patches

`build.sh` clones the pinned source to `ghostty-<commit>-patched` in the cache
and applies each patch `manifest.json` lists under `source.patches`. It stops
when a file's SHA-256 is not the listed one or a patch does not apply. The
staged tree names its patches in `PATCHES`, so a tree built with others is
rebuilt, and a changed manifest gives CI a new cache key.

| Patch | Fault it repairs |
| --- | --- |
| `regional-indicator-width.patch` | A flag took 4 cells without mode 2027; xterm.js and `vt100` give each letter one. |
| `keep-variation-selectors.patch` | U+FE0E and U+FE0F were dropped after some characters (`☝`, digits); xterm.js keeps them. |
| `erase-ends-wrap-above.patch` | Erasing a row left the row above marked as wrapped onto it, so a wider window or a copy joined them. |
| `repeat-last-character.patch` | `CSI b` repeated the last character even when another control came after it; xterm repeats nothing. |
| `alternate-screen-starts-empty.patch` | The alternate screen opened plain while a background colour was set, kept its old text when opened again, and took the scroll region and tab stops of the main one; xterm.js opens it empty, in that colour, with its own. |
| `symbol-width.patch` | U+2630 and other signs Unicode 16 made wide took 2 cells; xterm and xterm.js give them 1. Signs made wide after Unicode 11 (🫠, 🛖) take 1 too, as in xterm.js, and U+1F93B and U+1F946 take 2. |
| `reverse-index-ends-wrap.patch` | `ESC M` on the top row at the right edge kept the pending wrap, so the next character landed a row lower. |
| `zero-count-is-one.patch` | A count of 0 in `CSI I S Z L M P a e` did nothing; xterm takes it as 1. |
| `one-mouse-event-mode.patch` | `CSI ? 1003 l` after `CSI ? 1002 h` left mouse events on; in xterm one event mode replaces another and any reset ends them. |
| `wrap-moves-with-row.patch` | Whether a row goes on from the one above stayed with the place, not the row, and any erase ended the wrap onto the next row; in xterm.js a row takes it along when it scrolls, and only a line feed or an erase from its first column ends it. |
| `coloured-blanks-stay-on-row.patch` | Cells with only a background colour at the end of a row made extra rows in a narrower window. |
| `prompt-clear-keeps-no-rows.patch` | `CSI 2 J` at a prompt marked with OSC 133 moved the screen into scrollback; xterm only clears it. |
| `prompt-mark-moves-nothing.patch` | OSC 133 A, N or L away from column 0 started a new line, and at column 0 it ended the wrap from the row above. |
| `prompt-stays-on-resize.patch` | A resize erased a prompt marked with `redraw=1` or `redraw=last`. |
| `prompt-blank-rows-reflow-as-blank.patch` | A new width kept blank rows that carry a prompt mark, so the screen got extra rows. |
| `cut-colour-sets-nothing-else.patch` | `CSI 38;1 m` or `48;2;1 m` left its numbers to set bold or other styles; xterm.js spends them on the colour. |
| `cursor-shape-follows-screens.patch` | The cursor shape went back to the older one when the alternate screen closed; xterm.js keeps one shape. |
| `delete-and-soft-hyphen-print-nothing.patch` | DEL and U+00AD took part in a row; xterm.js drops them. |
| `ill-formed-text-prints-nothing.patch` | A byte that is not UTF-8 printed U+FFFD; xterm.js drops it. |
| `string-keeps-signs.patch` | A character beyond ASCII ended an APC string and the rest was printed. |
| `sequence-ends-at-sign.patch` | A character beyond ASCII inside a cut sequence was lost with the text after it; xterm.js ends the sequence there. |
| `clipboard-by-name.patch` | OSC 52 without a name, OSC 1337 Copy and OSC 5522 counted as the system clipboard, and a read answered with another name than asked. |
| `clipboard-cleared-by-bad-text.patch` | OSC 52 with text that is not base64 did nothing; xterm.js clears the clipboard. |
| `status-of-protection.patch` | `DCS $ q " p` and `" q` had no answer. |
| `one-mouse-format.patch` | Modes 1006 and 1016 could both be on; in xterm.js one replaces the other. |
| `soft-reset-ends-paste-mode.patch` | `CSI ! p` left bracketed paste, focus events and synchronized output on. |
| `reports-of-shown-state.patch` | Modes 47, 1047 and 1049 reported three states, and `CSI 6 n` counted from the region in origin mode; xterm.js reports the screen shown and counts from its top. |
| `grapheme-mode-changes-nothing.patch` | `CSI ?2027 h` joined emoji and skin tones into one cell; OpenCode sends it unasked, and xterm.js has no such mode. |
| `resize-cuts-rows-below-cursor.patch` | Fewer rows moved text into history while rows below the cursor stayed; xterm.js cuts the rows below the cursor first, whatever they hold. A resize also ends a pending wrap. |
| `resize-moves-cursor-by-rows.patch` | A new width put the cursor on another row than the App's xterm.js, which counts the rows every line gains or loses, and forgot that the first row goes on from one that has left the history. The cursor's column still follows its text: xterm.js writes the next character inside a word. |
| `erase-past-edge-erases-nothing.patch` | `CSI K` or `CSI J` after a character in the last column erased that character; the cursor is past it. |
| `scroll-up-keeps-no-history.patch` | `CSI S` moved rows into history; xterm.js drops them. |
| `saved-cursor-stays-on-text.patch` | `ESC 8` went back to the same row of the screen after it had scrolled, and brought back a pending wrap; xterm.js goes to the row the text moved to. |
| `underline-colour-resets-to-white.patch` | `CSI 59 m` went back to the text colour; xterm.js underlines in white until `CSI 0 m`. |
| `columns-stay-on-132.patch` | `CSI ?3 h` with mode 40 made the screen 132 columns wide in a pane of another width; xterm.js keeps the width. |
| `saved-cursor-keeps-wraparound.patch` | `ESC 8` left mode 7 as it was; xterm.js saves and restores it, and turns it on when nothing was saved. |
| `restore-keeps-unsaved-character-sets.patch` | `ESC 8` without a save put the character sets back to ASCII; xterm.js keeps them. |
| `pattern-keeps-style.patch` | `ESC # 8` filled the screen with plain letters and ended the scroll region and origin mode; xterm.js gives the letters the style of the cursor and keeps both. |
| `origin-counts-relative-moves.patch` | A relative move in origin mode did not add the top of the region again, as xterm.js does. |
| `tab-stops-stay-on-resize.patch` | A resize put the tab stops back to every 8 columns; xterm.js keeps the ones the program set. |
| `colon-after-attribute-is-skipped.patch` | `CSI 1:1 m` set nothing; xterm.js skips what follows the colon and sets bold. |
| `scroll-down-adds-plain-rows.patch` | `CSI T` filled the new rows with the background colour, and a count of 0 did nothing; xterm.js adds plain rows and counts 0 as 1. |
| `no-guarded-areas.patch` | `ESC V` and `ESC W` protected cells from an erase; xterm.js does not know them. |
| `tab-back-waits-after-last-column.patch` | `CSI Z` after a character in the last column moved the cursor; xterm.js leaves it there. |
| `only-backspace-wraps-back.patch` | With mode 45 `CSI D` went to the row above too, and mode 1045 wrapped from the top row to the bottom one; in xterm.js only a backspace goes back, and no further than the top. |
| `half-of-wide-takes-style.patch` | The half left of an overwritten wide character lost its style; xterm.js gives it that of the cursor. |
| `restore-hides-underline-and-link.patch` | `ESC 8` left an open link on, and brought a saved underline back with its kind and colour; xterm.js hides or shows both by whether either was on when saved. |
| `wrapped-line-lays-out-its-text.patch` | A new width kept the background colour after the text of a wrapped line; xterm.js clears it, or its first cell in a narrower window. |
| `wider-alternate-keeps-wraps.patch` | A wider window ended every wrap on the alternate screen; xterm.js keeps them. |

Drop a patch when the pinned commit has the repair. To change one, edit a clone
of the pinned source, save `git diff` to `patches/`, and update its SHA-256.

The `aarch64-apple-darwin` library sums in the manifest are of the build without
patches: `fetch.sh` and `audit.py` refuse a patched build on a Mac until someone
records its sums. `ci-stage.sh` checks headers only and is not affected.

Both library forms are built by one `-Demit-lib-vt` build: `build.zig`
installs the shared library and `libghostty-vt.a` together (checked against
`build.zig` at the pinned commit), so no separate static invocation exists.

## Scripts

| Script | Job |
| --- | --- |
| `build.sh [staging-dir]` | Builds from the pinned commit and stages `include/`, `lib/`, `LICENSE`, `SHA256SUMS`; verifies exported symbols and dependencies before staging |
| `fetch.sh [staging-dir]` | Hands a verified tree to a CI job or dev shell, printing `GHOSTTY_VT_LIB_DIR` and `GHOSTTY_VT_INCLUDE_DIR`; builds only when no verified tree is cached |
| `ci-stage.sh [staging-dir]` | CI helper: runs `build.sh` on cache miss, verifies `SHA256SUMS` and pinned header checksums, installs Linux software Vulkan, and exports env vars |
| `audit.py` | Measures sizes, dependencies, symbols and the real link cost; optionally audits a built `rupd` and `roundup.app` |

`lib.sh` holds what the scripts share (manifest reads, staging layout,
SHA-256 verification). Environment knobs: `GHOSTTY_VT_TARGET`,
`GHOSTTY_VT_SOURCE`, `GHOSTTY_VT_ZIG`, `GHOSTTY_VT_CACHE_DIR`,
`GHOSTTY_VT_BUILD_FROM_SOURCE=1`, `GHOSTTY_VT_PREBUILT_DIR`.

`fetch.sh` prefers a cached verified tree. Upstream publishes prebuilt
libraries only for released libghostty-vt versions
(`release.files.ghostty.org`); the pinned dev commit has none, so the cache
is filled either from `GHOSTTY_VT_PREBUILT_DIR` (an existing install tree,
verified against the manifest) or by `build.sh`.

## Measured (aarch64-apple-darwin, commit c390e71)

From `audit.py --staging <fetch.sh output>`:

| Artifact | Raw | Stripped |
| --- | ---: | ---: |
| `libghostty-vt.1.1.1.dylib` | 2,283,640 | 1,933,920 (`strip -x`), 2,152,320 (`strip -S`) |
| `libghostty-vt.a` | 12,836,608 | 3,090,640 (`strip -S`), 2,999,424 (`strip -x`) |
| headers (`include/`) | 562,800 | — |

Link cost of a real consumer, measured by building and running Ghostty's
`c-vt-hello` example both ways:

- dynamic: 34,160-byte binary + the staged dylib (~1.93 MB stripped) at runtime
- static: 2,842,688-byte binary with the archive linked in — the archive's
  12.8 MB is debug info and unused objects; the linker takes ~2.6 MB for
  what a hello program uses, so a full VT consumer costs more, but no
  consumer pays 12.8 MB

`otool -L` of the dylib shows exactly two entries:
`@rpath/libghostty-vt.1.dylib` (its own install name) and
`/usr/lib/libSystem.B.dylib` — zero non-system dependencies. All 211
exported symbols are `ghostty_`-prefixed. The static archive links the same
way (only libSystem.B.dylib): simdutf and highway are vendored, and
`libghostty-vt-static.pc`'s `Libs.private` is empty.

### rupd (measured)

`audit.py --daemon-bin target/release/rupd` on this checkout's release build:

- 18,133,600 bytes, unstripped (`optimized + debuginfo`), against the
  20,000,000-byte `docs/release-size.md` cap — within it, and the shipped
  workspace-stripped artifact measures 13,487,768 bytes (docs) with more
  headroom
- `links_libghostty_vt: false` — the Daemon stays out of this change, and
  the audit fails any rupd that links libghostty-vt

### Rebuild reproducibility (measured, honest)

A from-source rebuild by `build.sh` (same checkout, fresh prefix, fresh Zig
global cache) produced a functionally identical dylib: same size, same 211
symbols, same `otool -L` — but **not byte-identical**. Byte comparison
against the pinned artifacts shows all drift comes from build paths Zig
embeds in debug info: the dylib's strtab holds the `.zig-cache` object dir
path of that build, and the archive's `__.SYMDEF` member offsets shift with
it.

A dedicated two-build experiment (`-Dstrip`, two independent checkouts in
different directories, two cold Zig global caches) measured:

| Artifact | Bytes | Byte-reproducible? |
| --- | ---: | --- |
| dylib with `-Dstrip` | 1,933,880 | yes — both builds identical |
| archive with `-Dstrip` | 3,737,944 | no — 253 differing bytes, all Zig anonymous symbol names (`___anon_<counter>`) regenerated per build |
| dylib without `-Dstrip` | 2,283,640 | no — embedded `.zig-cache` path in debug info |

Consequences, encoded in the scripts:

- `fetch.sh` and `audit.py` verify the *cached, approved* tree against the
  pinned checksums — a rebuild never silently replaces it
- `GHOSTTY_VT_BUILD_FROM_SOURCE=1` holds the fresh rebuild to the pinned
  checksums and fails on drift: CI ships the approved artifacts, not the
  last rebuild's
- `build.sh` records a byte-exact reproduction as a success line and a
  drift as a warning naming where the pin is re-verified
- if CI ever needs a checksum-stable dylib rebuilt from source, `-Dstrip`
  is the measured candidate (its dylib reproduced byte for byte); the
  archive cannot be pinned byte-exactly by checksum under any flag tried

### Recommendation: dynamic for the App, never for the Daemon

- **App (`roundup`)**: link dynamically and ship the dylib in
  `Contents/Frameworks`. Cost at rest: ~1.93 MB stripped, in the Frameworks
  folder rather than the app binary; the Daemon and every other helper stay
  free of it.
- **Static** is only worth it when a single self-contained binary matters
  (a CLI), and then `strip -S`'d: 3.09 MB archive instead of 12.8 MB.
- **`rupd`**: untouched. The audit fails if a supplied `rupd` links
  libghostty-vt or exceeds `docs/release-size.md`'s 20 MB cap
  (`audit.py --daemon-bin target/<host>/release/rupd`).

### macOS bundling facts (docs/app-bundle.md)

The dylib is built with install ID `@rpath/libghostty-vt.1.dylib`, so
bundling needs no `install_name_tool` on the library itself:

1. Copy `libghostty-vt.1.dylib` (or the `libghostty-vt.1.1.1.dylib` +
   symlinks triple) into `Contents/Frameworks`. Tauri 2.12.4's
   `bundle.macOS.files` maps paths relative to `Contents`, so
   `"Frameworks/libghostty-vt.1.dylib": <source>` lands it there — the same
   mechanism the sidecar already uses for `MacOS/sidecar`. (`bundle.macOS.frameworks`
   also exists and copies into `Contents/Frameworks`, but it is aimed at
   `.framework` bundles; the files map is the plain-file fit.)
2. The consuming binary (`roundup`) must carry
   `LC_RPATH = @executable_path/../Frameworks` to resolve
   `@rpath/libghostty-vt.1.dylib`. `audit.py --app <roundup.app>` checks the
   rpath, the Frameworks copy and that resolution, and fails otherwise.
3. Any edit (`install_name_tool -add_rpath ...` on `roundup`, or a strip of
   the dylib) invalidates existing signatures: re-sign afterwards
   (`codesign --force --deep --sign -` for the local ad-hoc recipe; Tauri
   owns signing for release bundles).

## Audit

```sh
tools/ghostty-vt/fetch.sh target/ghostty-vt/staging
python3 tools/ghostty-vt/audit.py --staging target/ghostty-vt/staging
python3 tools/ghostty-vt/audit.py --staging target/ghostty-vt/staging \
    --daemon-bin target/<rust-host>/release/rupd \
    --app target/<rust-host>/release/bundle/macos/roundup.app
```

Exit 0 requires: manifest checksums match, every dylib dependency is a
system library, every exported symbol is `ghostty_`-prefixed, and the smoke
program builds and runs against both the dylib and the archive. `--daemon-bin`
additionally requires the 20 MB cap and no libghostty-vt link; `--app`
requires the Frameworks placement, rpath and resolution above. `--json`
prints the full report for a Pad.
