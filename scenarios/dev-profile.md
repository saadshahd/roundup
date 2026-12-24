# Dev build size

Module: `Cargo.toml`. Ids: DP8752a, DP8752b, DP8752c. Source: #8752, where the owner's Mac ran out of disk (192 GB in `target/`, 754,560 `.o` files in `target/debug/deps`) because dev and test builds carry full debug info and macOS keeps every codegen unit's `.o` file beside its rlib.

**DP8752a dev and test builds write little debug data.** Given the workspace dev profile, when `cargo test --workspace --no-run` runs from an empty target directory, then `target/debug` holds fewer bytes (`du -sk target/debug`) and fewer `.o` files in `target/debug/deps` than the same command on `origin/main`, measured on Linux (policy; observer: the PR body reports both pairs of numbers; the change is `[profile.dev]` `debug = "line-tables-only"` and `[profile.dev.package."*"]` `debug = false` in `Cargo.toml`, or the setting the measurement shows smaller).

**DP8752b a panicking test still names its workspace line.** Given a workspace test that panics under `RUST_BACKTRACE=1`, when the profile of DP8752a is in force, then the backtrace prints `file:line` for the workspace frames (policy; observer: the PR body shows one such backtrace from a throwaway panicking test, not committed).

**DP8752c the optimised packages and release stay.** Given `Cargo.toml`, when the dev profile changes, then each `[profile.dev.package.<name>] opt-level = 3` entry (Check 1) and `[profile.release]` (Check 2) stay, so the time budgets the entries hold and `rupd.dSYM` (HD8493e) stand. `agents` has no entry, so that an edit to it rebuilds unoptimised; the receipt scanner that B5718a/b time within 5 s lives in `crates/receipts`, which has one (policy; observer: the diff of `Cargo.toml` against `origin/main`, and `cargo nextest run -p agents --lib -E 'test(b5718)'` with each test under 5 s).

Checks already on main:

1. `Cargo.toml`, the `[profile.dev.package.vt100]`, `[profile.dev.package.serde_json]`, `[profile.dev.package.receipts]`, `[profile.dev.package.sha2]` and `[profile.dev.package.libsqlite3-sys]` headings.
2. `Cargo.toml`, the `[profile.release]` heading.
