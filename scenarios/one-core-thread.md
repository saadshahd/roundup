# One thread owns the Rail and the runs

Modules: `crates/agents` (`src/lib.rs`, `src/locks.rs`, `src/rail_view.rs`, every caller of `.rail()` and `.runs()`), `crates/rupd` (callers), repo root (`clippy.toml`). Ids: OC11668a–OC11668e, OC12898a. Work order: [#11668](https://github.com/saadshahd/roundup/issues/11668). Terms: Daemon, Rail, Agent, Terminal, Extension (`GLOSSARY.md`). Principles: P17. No public RPC or contract changes.

Measured by code read at ee1f577491b, nothing run: two mutexes, `Shared.rail` and `Shared.runs`, guard the Rail and the runs. Taking the Rail twice, or an Extension call that calls back, deadlocks the Daemon; each waiter that blocks in `agent_lock` adds a blocking thread (243 threads seen); the code has 452 `.rail()` and 197 `.runs()` call sites.

After this, `State { rail: Rail, runs: HashMap<AgentId, Agent> }` lives on one OS thread named `rupd-core` (an OS thread because the Rail's SQLite calls are sync). The one door is `Core::call(f) -> T`: async only, a bounded tokio `mpsc` in, a `oneshot` out, no sync twin. Code inside the closure is sync and cannot await, and the closure can only be reached by awaiting, so taking the Rail twice does not compile. No new crate: tokio-rusqlite needs rusqlite ^0.44 against the pinned `=0.40.2`; ractor and kameo need a message enum per call over about 650 sites. Mergeable after #11666 and #11667 (both closed).

## Checks on main

1. `crates/agents/src/lib.rs`, `Shared`: the fields `rail: Mutex<rail::Rail>`, `runs: Mutex<HashMap<AgentId, Agent>>` and `door_lifecycle: tokio::sync::RwLock<()>`.
2. `crates/agents/src/rail_view.rs`, `agent_lock`: `block_in_place` on a contended lock; `RunsGuard` in the same file.
3. `scenarios/published-reads.md`, PV11667a–PV11667d, and `scenarios/effects-after-guard.md`, AE11666a–AE11666d: readers already load the published view and effects already run after the guard, so the owner holds no IO a reader waits on.
4. `clippy.toml`, `disallowed-methods`: bans `spawn_blocking` and `std::thread::spawn` outside lanes (LN11662); the owner thread is the one named exception.

**OC11668a one door, no mutex.** Given the Daemon built after the swap's last step, when `crates/agents` is read, then `Shared` holds a `Core` handle and no `Mutex` of the Rail or the runs; `agent_lock`, its `block_in_place`, `RunsGuard` and the lock-order comments are gone, no `.rail()` or `.runs()` guard accessor remains, and every read or write of the Rail or runs goes through `Core::call`, which is `async` and has no sync twin. `door_lifecycle` is removed when the closure that holds the Door's state serializes what it did, else the PR names the clause that keeps it. Test: `oc11668a_no_lock_accessor_or_sync_door_remains` (`crates/agents/tests/`), a source scan failing on `agent_lock`, `RunsGuard`, `block_in_place` and a `pub fn call` that is not `async` in `crates/agents/src`. Policy: that taking the Rail twice no longer compiles is the type system's, shown by one `compile_fail` doctest on `Core::call`.

**OC11668b the owner thread count stays flat.** Given a test closure holding the owner for 1 s, when 200 `terminal` RPCs arrive, then the process thread count after them is within 8 of the count before, and once the closure returns every RPC replies. Today each waiter adds a thread (about +200). Test: `oc11668b_waiting_callers_add_no_threads` (`crates/rupd/tests/`), reading `/proc/self/status` `Threads:` before and during the hold, Linux only.

**OC11668c the queue is bounded and a slow closure is caught.** Given the door's queue full, when a caller sends, then it awaits its turn and never blocks a thread or drops the call; given a closure that runs over 50 ms in a test build, then the owner panics naming the closure's call site. Test: `oc11668c_a_full_queue_awaits_and_a_slow_closure_panics_in_test_builds` (`crates/agents/src/core/tests.rs`), asserting the sender is pending (not blocked) while the queue is full and the panic message for a 60 ms closure.

**OC11668d the owner never blocks on the runtime.** Given `clippy.toml` after the swap's last step, when `just ready` lints the workspace, then `tokio::runtime::Handle::block_on` is in `disallowed-methods` with its reason, and `std::thread::Builder::spawn` for `rupd-core` carries the one allow. Policy: `just ready` runs clippy, which fails a `block_on` on the owner thread; no test rereads `clippy.toml` (rule 10).

**OC11668e behavior is unchanged.** Given the scenario tests of `crates/agents` and `crates/rupd` that pass on main, when a step of the swap lands, then every one still passes without edit other than the call syntax and `PV11667a`–`PV11667d` and `AE11666a`–`AE11666d` hold. The swap lands as one PR per module group, in the order of the step plan on #11668: the first adds `Core` and may move no caller, each later one moves its group's callers to `Core::call` and adds no `.rail()` or `.runs()` caller, and the old accessors stay only until the last step, after which no second API stays beside the first. Test: the existing suites; no new test. Policy: the user allowed the steps on 2026-12-23 ~12:40 UTC; asked "May it land in module-by-module PRs, with the old accessors shrinking each step and the 'no second API' check applied only to the last one?", they answered "Allow steps (Recommended)". OC11668a and OC11668d are checked only on the last step, and progress goes on the Issue.

**OC12898a spawn writes no file on the owner.** Given a `spawn` request with `lean`, `start_settings` and `extra_dirs` set and a filesystem that takes 100 ms per write in a test build, when the Agent is started, then the `rupd-core` thread runs no write of the lean, start-settings or extra-dirs files, no closure trips the 50 ms timer of OC11668c, the files exist before the Agent's first launch reads them, and a failed write replies the same error as today and leaves no Agent row. Today `insert_node` calls `Launcher::save_lean`, `save_start_settings` and `save_extra_dirs` inside the closure (`crates/agents/src/spawn.rs`). Test: `oc12898a_spawn_files_are_written_off_the_owner` (`crates/agents/src/spawn.rs` tests), recording the writing thread's name through a delaying writer and asserting it is not `rupd-core`, the files exist on reply, and a failing writer leaves the Rail without the Agent.

## Verification

Policy: in-memory fixtures, no child process, PTY, browser or real vendor.

| Command | Pass | Failure row, one per failure |
|---|---|---|
| `cargo nextest run -p agents -E 'test(oc11668) \| test(oc12898)'` | exit 0, OC11668a, OC11668c and OC12898a selected | command, exit code, failed test or missing selection |
| `cargo nextest run -p rupd -E 'test(oc11668b)'` | exit 0, OC11668b selected | command, exit code, failed test or missing selection |
| `cargo clippy --workspace --all-targets` | exit 0 | command, exit code, the lint |

The shell command for the first row uses a plain `|` (the table escapes pipes for Markdown).
