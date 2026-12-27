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

Both library forms are built by one `-Demit-lib-vt` build: `build.zig`
installs the shared library and `libghostty-vt.a` together (checked against
`build.zig` at the pinned commit), so no separate static invocation exists.

## Scripts

| Script | Job |
| --- | --- |
| `build.sh [staging-dir]` | Builds from the pinned commit and stages `include/`, `lib/`, `LICENSE`, `SHA256SUMS`; verifies exported symbols and dependencies before staging |
| `fetch.sh [staging-dir]` | Hands a verified tree to a CI job or dev shell, printing `GHOSTTY_VT_LIB_DIR` and `GHOSTTY_VT_INCLUDE_DIR`; builds only when no verified tree is cached |
| `ci-stage.sh [staging-dir]` | CI helper: runs `build.sh` on cache miss, verifies `SHA256SUMS` and pinned header checksums, installs Linux software Vulkan unless `GHOSTTY_VT_VULKAN=false`, and exports env vars |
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
