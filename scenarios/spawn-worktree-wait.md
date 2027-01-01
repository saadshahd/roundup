# A spawn that makes a Worktree waits for it (SWW13412)

Module: `crates/rup` (`src/mcp.rs`, `src/mcp/agent_tools.rs`). Terms: Agent, Door, Worktree (`GLOSSARY.md`). Acceptance for [#13412](https://github.com/saadshahd/roundup/issues/13412). Id: SWW13412.

## Checks on main

1. `crates/rup/src/mcp.rs`, `call`: every tool call waits `CALL_TIMEOUT` (10 s, `crates/rpc/src/lib.rs`), then answers `-32004` "got no answer from the Daemon within 10 s".
2. `scenarios/spawn-worktree-rollback.md`, heading **SW10496b**: the Daemon's worktree step may take up to 28 s before it answers or fails with `worktree_failed`.
3. `scenarios/spawn-timeout-pr-link.md`, heading **SA11346a**: a timed-out spawn names the child it started; that stays as written.

## Scenarios

**SWW13412 an `agent_spawn` that makes a Worktree is waited for as long as the Daemon may take.** Found by #13412: `agent_spawn {worktree: {branch}}` answered "got no answer from the Daemon within 10 s; the Daemon is busy" while the spawn went on to succeed (worktree step about 9.5 s under 25 running Agents), and the Door needed three more calls to learn the child had started. Given an `agent_spawn` call with `worktree` set, when the shim waits for the Daemon's answer, then it waits `SPAWN_WORKTREE_CALL_TIMEOUT` (a new constant, 30 s, the App's call bound of D9 and above SW10496b's 28 s), so a worktree step that takes 12 s returns the child's id in the normal reply and no `-32004`. Given an `agent_spawn` with no `worktree`, or any other tool, then the bound stays `CALL_TIMEOUT` and the timeout text is unchanged. Given a worktree spawn that still gets no answer inside the longer bound, then SA11346a holds as written and the text names the bound actually waited. Tests: `sww13412_a_worktree_spawn_slower_than_ten_seconds_returns_the_child` (clock injected, Daemon double held 12 s), `sww13412_a_spawn_without_a_worktree_still_times_out_at_ten_seconds`, in `crates/rup/tests/`.

Observer (policy): `cargo nextest run -p rup sww13412`; exit 0 means every then-clause holds.
