# Remove the readback Daemon methods and the readback Role

Module: `crates/agents`, `crates/contracts`, `crates/rupd`, `crates/rup`, `packages/contracts/generated/`, `apps/desktop` (Project settings, the fake App), the aimock fixture and `GLOSSARY.md`. Source: #8703, the user's 2026-12-06 choice: "strip out unused shit like readback and flows". Ids: RR8703a–RR8703c. Journey: Understand and Intervene (`.agents/data/journey.md`). This specification orders implementation; it claims no delivered behavior.

Policy: #8702 removed the App's callers of `agent.readback`, `agent.readbackStart`, `agent.explain` and `agent.findDefects`. This file retires every clause of `scenarios/readback.md` (RB1–RB9), `scenarios/readback-explain.md`, `scenarios/readback-findings.md`, `scenarios/readback-lines.md`, `scenarios/readback-rank.md`, `scenarios/readback-skill.md` (RS1–RS6), `scenarios/readback-stops.md`, A7686 (`scenarios/models.md`) and the `readback` Role clauses of CC2 (`scenarios/cost-cut.md`) that those files still hold. The implementation deletes those files with the code, and keeps each unrelated clause. Kept, because the App reads them: `agent.callPaths` (Logic's symbol list and Trace) and `agent.repeatScan` (Repeats). One PR, since a split would leave the Role and its callers on two interfaces (rule 3).

**RR8703a the Daemon serves no readback, explain or defect method.** Given the Daemon after the PR, when a client calls `agent.readback`, `agent.readbackStart`, `agent.explain` or `agent.findDefects`, then each gets the unknown-method refusal; `crates/agents/src/readback.rs`, `explain.rs` and `findings.rs`, their route policy entries, their types in `crates/contracts`, the `rup` MCP tool entries and their `packages/contracts/generated/` bindings (regenerated from `crates/contracts`) are gone, and `agent.callPaths` and `agent.repeatScan` still answer as before (the App no longer calls `agent.callPaths`, CHV1–CHV9, #12826; the Daemon's half stays). Assert `rr8703a_the_daemon_refuses_the_removed_agent_methods` in `crates/rupd/tests/` by calling the four methods and the two kept ones.

**RR8703b the readback Role is gone.** Given a Project after the PR, then `Role::ALL` lists `door` and `subagent` only, `project.get`'s `models.roles` has no `readback` row, `project.setModels` for `readback` is refused as an unknown Role, Project settings shows no readback Model or Effort row, and no launch profile or brief text for it exists. A Project file that holds a `readback` row loads without error and drops the row. Assert `rr8703b_the_readback_role_is_gone` in `crates/agents` for the Role list and the stored row, and `rr8703b_project_settings_has_no_readback_row` in `apps/desktop/src/` by role and name.

**RR8703c nothing that only readback used remains.** Given the repository after the PR, then the fake App's handlers for the four methods, the aimock readback fixture, the `GLOSSARY.md` entries that only they used (Readback, its result shapes and its Role) and the Rust and web tests that only they used are gone, no retained test is weakened, and `pnpm slop` and `just check` pass with no unused export. Policy: asserted by `just check`, not a unit test. The PR retires the scenario files named above.

Checks on main:

1. `crates/agents/src/readback.rs`, `explain.rs`, `findings.rs`: the modules removed.
2. `crates/agents/src/brief.rs`, `Role`: `Role::ALL`.
3. `crates/contracts/src/agent.rs`: the contract types the PR removes.
4. `scenarios/readback.md`, RB1; `scenarios/models.md`, A7686: the clauses retired.
5. `apps/desktop/src/changes/`: the App has no reader of `agent.callPaths` (CHV1–CHV9, #12826); Repeats keeps `agent.repeatScan`.
