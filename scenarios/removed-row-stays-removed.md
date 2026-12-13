# A removed finished child stays removed

Module: `crates/agents` (rail, removal, ending). Ids: RRR9952a–RRR9952b. Work order: [#9952](https://github.com/saadshahd/roundup/issues/9952). Terms: Agent, Door, Terminal, Rail, Worktree (`GLOSSARY.md`). Extends FOP5978f (`scenarios/fork-open.md`) from a stopped forked Agent to a finished child under a Door; builds on IA8643d (`scenarios/instant-actions.md`) and RM9142a (`scenarios/removal-failure-cause.md`). Tests use an in-process Daemon, a fake `claude` and a temporary git Project; no network, no model, no display. Adds no RPC and no public type.

**RRR9952a no later path re-inserts a removed row.** Given a finished child Agent under a Door, when the user removes it with `rail.remove` and any one of these then fires: a status write by the ended Agent, a Door settlement note, a digest, a wake, a Door, Terminal or helper row refresh, an `agent.resume` of its conversation, or a Rail move of a sibling, then `rail.tree` omits the child after each path, and no `rail.*` event names it as present. Test: `rrr9952a_a_removed_finished_child_stays_removed` in `crates/agents/tests/scenarios/fork_open.rs`, beside `fop5978f_a_forked_removal_leaves_the_row_removed`, one case per path.

**RRR9952b a path that re-inserts the row is repaired.** Given a path of RRR9952a under which the row came back, when the fix lands, then that path leaves it removed through the one writer of the Rail's rows in `crates/agents`, and the test's case for that path passes. When every path already leaves it removed, the PR adds the test alone and records each path's result on the Issue. Test: the same cases of `rrr9952a_a_removed_finished_child_stays_removed`.

Checks on main:

1. `scenarios/fork-open.md`, FOP5978f: `fop5978f_a_forked_removal_leaves_the_row_removed` in `crates/agents/tests/scenarios/fork_open.rs`.
2. `crates/agents/src/removal.rs`, `Agents::remove`: the removal the test calls.
3. `crates/agents/src/ending.rs`: the ended Agent's status write.
