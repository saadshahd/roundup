# TS16's wake guard stays green on loaded runners

Module: `crates/rupd/`

Scope: `crates/rupd/tests/ts16_wake_on_starting.rs`, `crates/rupd/tests/support/rupd_harness.rs`, `crates/rup/tests/e2e/fake_claude.py` and the wake path its failure names (`crates/rupd/src/wake.rs`, `crates/agents/src/rail_view.rs`). No `.github/workflows/` except `check.yml`, no `.agents/`. Source: #10393, PR #10334 run 49739222222: attempt 1, `rust 1` job 153224877392, failed `ts16_a_wake_on_a_starting_agent_waits_for_its_first_turn_to_end` on try 1 at `ts16_wake_on_starting.rs:81` (`left: 1, right: 0`, a `[wake]` note before the first turn was released) and passed on try 2; attempts 2 and 3 passed it on try 1, and their `rust 1` failures were other tests (`gpu-terminal-engine`, `ghostty-vt`).

## Checks on main

1. Guard: `crates/rupd/tests/ts16_wake_on_starting.rs`, `ts16_a_wake_on_a_starting_agent_waits_for_its_first_turn_to_end`, holds TS16's then-clause (`scenarios/agent-turn-status.md`).
2. Rerun-green rule: `scenarios/ci-verdict.md`, heading CI7295m.
3. Test rules: `AGENTS.md`, rule 10.

## Acceptance

**CI10393a the early `[wake]` note is traced to its cause.** Given the log of job 153224877392 and the guard's source, when the note is read against the wake path (`finished_of` and `decide` in `crates/rupd/src/wake.rs`, `owing_first_turn` in `crates/agents/src/rail_view.rs`) and the held first turn of `fake_claude.py` (`FAKE_CLAUDE_HOLD_FIRST_TURN`), then the PR names the cause as a test-side race, a harness fault or a product defect in TS16's path, and a product defect gets a scoped Issue of its own (policy; observer: the PR body and the diff).

**CI10393b the guard passes 20 runs in a row under load.** Given `ts16_a_wake_on_a_starting_agent_waits_for_its_first_turn_to_end`, when `cargo nextest run -p rupd ts16_a_wake_on_a_starting_agent_waits_for_its_first_turn_to_end --retries 0` runs 20 times in a row while a CPU-bound process per core runs beside it, then every run passes, and the PR holds the count and the command (policy; observer: the PR body and its run output).

**CI10393c no weakening.** Given the PR, when its diff is read, then no test is skipped, weakened or deleted, no retry is added, no sleep or timeout is widened to hide the race, and the guard still fails when a `[wake]` note reaches the Door before the first turn's `Stop` (CI7295m, TS16) (policy; observer: the review of the diff).
