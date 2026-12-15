# A refused reviewer prompt or spawn names its cause (RC10262)

Module: `crates/agents` (`resume.rs`, `models.rs`, `opencode/models.rs`, `model_listing.rs`). Ids: RC10262a, RC10262b. Work order: [#10262](https://github.com/saadshahd/roundup/issues/10262). Terms: Agent, Engine, Model, Resume (`GLOSSARY.md`). Principles: P7, P11. Adds no RPC method. Stopped rows and `NOT_FOUND` are SRR10252 (`scenarios/stopped-reviewer-row.md`) and not repeated here.

## Checks on main

1. `crates/agents/src/resume.rs`, `Agents::reserve_resume`: an Agent with no saved conversation is `CONFLICT` with `<id> has no saved conversation`, whatever the Engine.
2. `scenarios/opencode.md`, **OA4**: no hook reports an OpenCode conversation id, so A21 saves none and A22/A37 refuse its resume.
3. `crates/agents/src/opencode/models.rs`, `models`: a call before the background read ends, or after a read that failed, sees the built-in list of one Model.
4. `scenarios/models.md`, **M12**: an id the Engine does not list is `INVALID_PARAMS` naming it.

**RC10262a a refused resume says why and what to do.** Given a stopped OpenCode Agent, when a coordinator calls `agent.prompt` with its Rail name, then the call is `CONFLICT` whose message says that OpenCode keeps no conversation to resume, that the Agent's row and Worktree remain, and to start a new Agent with `agent.spawn` naming the same Engine and Model; it never reads as a lost row. For an Engine that saves conversations, an Agent with none saved yet keeps the existing text. Test: `rc10262a_a_stopped_opencode_agent_prompt_names_why_it_cannot_resume`, in `crates/agents/tests/scenarios/`, asserting the code, the cause and the row still on the Rail.

**RC10262b a configured Model that disappears from the list is explained.** Given a Model the user or a coordinator configured for the opencode Engine, when `agent.spawn` or `rail.startDoor` names it and `models.list` does not offer it, then the call is `INVALID_PARAMS` that names the id, the ids offered, and why the list is short: `the list is the built-in stand-in: opencode models was not read (<reason>)` when the read has not ended or failed. A read that failed after an earlier good one leaves that good list in force, so an approved Model never drops from the offer because one later read failed. The refusal starts nothing (M12). Tests: `rc10262b_an_unlisted_model_names_why_the_list_is_short`, and `rc10262b_a_failed_reread_keeps_the_last_good_list`, in `crates/agents/src/opencode/`.

Policy: the wording of both messages is the builder's, holding the facts above. No visual change.
