# Agent tools take the caller's Project from the connection (PD11239)

Module: `crates/rup` (`src/mcp/`), with `crates/contracts` (`message.rs`), `crates/agents` (`rail/report_hint.rs`) and `crates/rupd` (Project resolution). Ids: PD11239a, PD11239b, PD11239c, PD11239d. Acceptance for [#11239](https://github.com/saadshahd/roundup/issues/11239). Adds no RPC method or domain term; changes the params of the tools named in PD11239a, so it follows the Contract recipe.

## Checks on main

1. `crates/rup/src/mcp.rs`, `with_own_id`: the shim already fills the caller's id for some tools.
2. `crates/rup/src/mcp/fixtures/c4-before.json`: the offered tool schemas that list `project` in `required`.
3. `crates/agents/src/rail/report_hint.rs`, `hint_text` and its test `i10569b_the_report_hint_examples_pass_the_schema`, which adds `project`, `id`, `result` and `next` itself.
4. `project_setWorktrees` in `scenarios/mcp.md`: `project` already optional, defaulting to the caller's Project.
5. `scenarios/report-names-its-delivery.md`, heading **RN10730a**: a report is recorded against the caller's own Work order.

## Scenarios

**PD11239a an Agent-facing tool takes `project` as optional and defaults to the caller's Project.** Found by #11239: over 2026-12-18 to 2026-12-20, 45 Agents hit `invalid params: missing field project` five times and `result belongs to another Project` twelve times on `message_report`. Given an Agent connection, when it calls `message_report`, `message_progress`, `message_reconcileWork`, `message_acceptResult`, `message_resolveResult`, `message_resumeWork`, `message_verifyResult`, `deliverable_get`, `deliverable_move`, `deliverable_remove`, `deliverable_resolve`, `pad_restore` or `pad_redoDelete` without `project`, then the call runs against the caller's Project and no schema lists `project` in `required`. Passing the caller's own Project key is unchanged. Test: `pd11239a_each_tool_runs_without_project_in_the_callers_project` in `crates/rup/tests/`, over `rup mcp` against an in-process Daemon.

**PD11239b `message_report` needs no `project` and no `id`.** Given an Agent with an open Work order, when it calls `message_report` with only `key`, `delivery`, `target`, `result`, `next`, `state` and `check`, then the report is recorded for the caller's own Attempt and the call returns no error; the schema lists neither `project` nor `id`. Test: `pd11239b_a_report_with_only_its_own_fields_is_recorded` in `crates/rup/tests/`.

**PD11239c a Worktree folder of the Project names that Project.** Given an Agent whose Project has Worktrees, when it passes one of its Worktree folders as `project`, then the call reaches the Project that owns that Worktree, as for its key; a folder or name of no Project of the caller is still refused with `result belongs to another Project`, and nothing is stored. Test: `pd11239c_a_worktree_folder_names_its_project` in `crates/rup/tests/`, for the accept and the refusal.

**PD11239d the closing hint and a tool-list guard hold the class closed.** Given the Job's closing hint for `message_report`, when it is parsed as written with no field added, then it passes the `ReportParams` schema and names every field the call still requires. Given the tools an Agent connection offers, when any tool's schema lists `project` in `required`, then the test fails unless the tool is on a short allow-list of cross-Project tools kept beside it, so a new tool that makes Agents repeat what the connection knows fails `check`. Tests: `pd11239d_the_report_hint_passes_the_schema_as_written` in `crates/agents/src/rail/report_hint.rs` (replacing `i10569b_the_report_hint_examples_pass_the_schema`), and `pd11239d_no_agent_tool_requires_project_unless_allowed` in `crates/rup/src/mcp/`.

Observer (policy): `cargo nextest run -p rup -p agents pd11239`; exit 0 means every then-clause holds.
