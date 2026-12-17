# Timing tests that turn main red

Module: `crates/perf`, `crates/rup` (tests only; no Daemon behaviour changes). Terms: Daemon, Agent, Attempt (`GLOSSARY.md`). Ids: CI10555a–CI10555d. Work order: #10555.

Scope: `crates/perf/tests/large_project.rs`, `crates/perf/large-project-budgets.json`, `crates/rup/tests/lean_extras.rs` and the helpers they use. No `.github/workflows/` except `check.yml`, no `.agents/`.

**CI10555a the first sampled read follows a warm Daemon.** Given the large Project of R5220 (`scenarios/perf-large-project.md`) and a `rupd` just started, when the gate samples reads, then the Daemon has first answered each sampled method once, outside the sample, before the first sampled call, so start-up work never lands in a sample or in the `TIMEOUT` of `agent.extras` (`r5220_every_read_is_under_budget_under_three_rail_listings`). The warm-up answers are not sampled; the sample still counts at least 20 calls per method.

**CI10555b a method's cost is judged against a baseline of the same run.** Given the large Project and a `rupd` whose read path is unchanged, when `models.list` is sampled, then its p95 stays under half the alone limit as R5355 holds, and a runner that is slow as a whole does not fail it: the test also samples a method that reads no Project data (a call whose answer is a constant) in the same run, and fails `models.list` only when its p95 is both over half the limit and over a fixed multiple of that baseline's p95 (`r5355_models_list_cost_is_not_the_project`). No `limit` in `crates/perf/large-project-budgets.json` rises (policy; review rejects a higher `limit`). A regression that makes `models.list` read the Project still fails it.

**CI10555c the relaunch test waits for the state it asserts.** Given a relaunched Job child (LC30) on a loaded runner, when the test calls `agent_resume` and `agent_prompt` while the relaunch runs, then it waits on the Daemon's own fact that the new Attempt is starting, not on the launch count alone, so the calls reach the Daemon while the Attempt is starting on every run, and the assertions of LC30 clause 3 hold unchanged (`lc30_a_relaunched_child_answers_resume_and_prompt_from_its_new_attempt`; no assertion is cut or weakened).

**CI10555d each fixed test passes 20 runs in a row.** Given the three tests above, when each runs 20 times in a row under CPU load of two busy processes, then every run passes, and the PR holds the command and the count (policy; observer: the PR body and its run output).
