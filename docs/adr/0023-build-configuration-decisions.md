# Build configuration decisions

Status: Accepted

## Decision

- `crates/contracts`: the generation command compiles even when a committed derived file is missing.
- `apps/desktop/src-tauri`: a release build loads the files embedded from `frontendDist`, never the dev server.
- `crates/herdr` (MC72): a build with schema checks validates every request against the pinned schema's `params` before sending it.
- `crates/rupd/clippy.toml`: Clippy reads only the nearest `clippy.toml`, so this crate-level file is the one rupd's lint uses.
- `crates/terminal`: tests start the test-support herdr-core as `herdr-core-test connect`, as the product starts the real core.
- `crates/agents` (WF8928): Worktree state is read in process; `git` still writes (`docs/worktrees.md`). Fixture entries for another crate's tests stay dev-dependencies.
- `crates/native`: the App's windows, menus and WebKit sit behind a feature, so the Daemon builds `native` without tauri (AMG9: the memory-pressure source). `native` is the sole repository-owned FFI owner; other crates inherit the workspace `forbid`.
- `clippy.toml`: pedantic lints apply only to modules that deny them (a function that decides and writes splits; no function takes two bools). A deletion receipt is written through `storage::ledger::retain(&Transaction, ..)`; no runtime check of the connection's mode stands in for that type, and Rail removal keeps its copy. Test-only code may unwrap, expect, panic and index; production code returns errors (RB3798b).

## Why

These were comments in the files above. The comment lint (T9440a) covers `.toml` files, so each decision moved here.
