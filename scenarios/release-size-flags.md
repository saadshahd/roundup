# Release size build flags

Module: `.github/workflows/check.yml`, `justfile`, `tools/release/`

Scope: the C9b release-size gate and its recorded evidence measure the `rupd` that `just` builds, with the SQLite features the `justfile` removes through `LIBSQLITE3_FLAGS`. Source: #10769, found by the review of #10764: the Linux `C9b native release size` step runs `cargo build --locked --release -p rupd` without the flag, so the gate reports the unflagged size (about 25.0 MB) while the shipped build is smaller, and `libsqlite3-sys` rebuilds whenever a `just` build and a plain `cargo` build alternate. No size cap changes (C9b, `scenarios/perf.md`).

**RS10769a the size gate builds the flagged Daemon.** Given the `C9b native release size` step on Linux, when it builds `rupd`, then `LIBSQLITE3_FLAGS` holds the value the `justfile` exports, so the measured executable is the one `just` builds and the recorded `size.json` is its size (policy; observer: the step's log shows the flag in the `libsqlite3-sys` build and the uploaded `release-Linux-*` artifact holds the flagged size).

**RS10769b one definition of the flag.** Given the `justfile` and `check.yml`, when the flag value changes, then it changes in one place and no plain `cargo` build in `check.yml` can differ from a `just` build: the workflow takes the value from the `justfile` or from a shared Cargo `[env]` entry, never a second copy of the string (policy; observer: `git grep -n "USQLITE_ENABLE_FTS3"` finds one definition outside `vendor/`).

**RS10769c no rebuild from alternation.** Given a `just` build followed by a plain `cargo build --release -p rupd` in the same checkout, when the second build runs, then it does not rebuild `libsqlite3-sys` (observer: `cargo build --release -p rupd -v` after a `just` build prints no `Compiling libsqlite3-sys`).

**RS10769d the macOS gate matches.** Given the macOS `C9b native release size` step on `main` (CI5458b), when it builds `rupd`, then RS10769a and RS10769b hold for it too.
