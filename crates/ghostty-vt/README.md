# ghostty-vt

Safe, idiomatic Rust wrapper over [libghostty-vt](https://ghostty.org), the
virtual terminal emulator C ABI. Raw declarations live in
[`ghostty-vt-sys`](../ghostty-vt-sys).

## Building

The library is linked at build time and loaded at run time from one
directory. Point `GHOSTTY_VT_LIB_DIR` at the directory holding
`libghostty-vt.dylib` (macOS) or `libghostty-vt.so` (Linux); the build embeds
an rpath to it on macOS so `cargo test` runs without `DYLD_LIBRARY_PATH`.
`GHOSTTY_VT_INCLUDE_DIR` is accepted for completeness; no headers are read at
build time (declarations are hand-written and pinned by the tests).

```sh
GHOSTTY_VT_LIB_DIR=…/zig-out/lib \
GHOSTTY_VT_INCLUDE_DIR=…/zig-out/include \
cargo test -p ghostty-vt
cargo clippy -p ghostty-vt -p ghostty-vt-sys --all-targets -- -D warnings
```

Without `GHOSTTY_VT_LIB_DIR`, the build scripts also probe `zig-out/lib`
beside this crate, beside `crates/`, and at the workspace root. If nothing is
found, `ghostty-vt-sys` still compiles with a warning and anything that links
fails with the usual `-lghostty-vt` not-found error.

Downstream binaries (the desktop app) must embed their own rpath, or run with
the library directory on the loader path.

## API map

| Type | Covers |
| --- | --- |
| `Terminal` | create/write/resize/reset, cursor/title/pwd, modes, scrollbar, scroll_viewport, selection, paste, grid refs |
| `Effects` | `write_pty`, title/pwd changed, OSC 133 semantic prompt, OSC 7501 program status, unknown sequences (OSC 7503), clipboard write/read, color scheme |
| `RenderState` | incremental `update`, dirty flags with `clean()`, rows with `RowId`, cells (grapheme text, resolved fg/bg, style flags, wide), cursor, colors/palette, image placements |
| `TrackedGridRef` | reflow-safe cell markers across scroll/resize/prune |
| `Search`, `Selection`, `Formatter` | find bar, derive/install selections, serialize to plain/VT/HTML |
| `KittyGraphicsRef` | image storage, pixels, placements |
| `KeyEvent`/`KeyEncoder`, `MouseEvent`/`MouseEncoder`, `Paste` | input encoders and paste framing |

Terminal methods take `&mut self` where the C call mutates; the type is `Send`
but not `Sync` — the caller serializes access.
