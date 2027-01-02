# A review dispatch survives a slow model list, a bare verdict call and a finished Codex reviewer (RD10550)

Module: `crates/agents` (`model_listing.rs`, `opencode/`, `codex/`, resume), `crates/rup` (`mcp/agent_tools.rs`) and `crates/rupd`. Ids: RD10550a, RD10550b, RD10550c, RD10550d. Work order: [#10550](https://github.com/saadshahd/roundup/issues/10550). Terms: Agent, Job, Rail, Resume, Terminal, Status (`GLOSSARY.md`). Principles: P7, P9, P11. Adds no RPC method.

## Checks on main

1. `crates/agents/src/model_listing.rs`, `Offer::record`: a failed read after a good one keeps the good list.
2. `scenarios/codex.md`, **CA2**: a Codex start that continues a saved conversation is refused; **CA8**: a stop without a done report is idle.
3. `scenarios/stopped-reviewer-row.md`, **SRR10252b**: a prompt to a stopped reviewer by name resumes it.
4. `scenarios/agent-turn-status.md`: an Agent's Kind comes from its Status.

**RD10550a a slow OpenCode model read keeps the last good list.** Given `models.list` read the OpenCode list once (a good read), when a later read of `opencode models` does not answer within its bound, then the OpenCode offer still holds the last good list and a configured Model in it is accepted by `agent.spawn`, never `INVALID_PARAMS`. Given a read that has never succeeded and has timed out, then the next `models.list` after the retry gap starts another read instead of keeping the built-in stand-in for the life of the process, and the last good list is kept in the data folder so a Daemon restart offers it before its own read ends. Tests: `rd10550a_a_timed_out_reread_keeps_the_last_good_list`, `rd10550a_a_failed_first_read_is_retried_after_the_gap`, `rd10550a_the_last_good_list_is_offered_after_a_restart` in `crates/agents/src/model_listing.rs`.

**RD10550b the check-report help shows the verdict object.** Given the `agent_check_report` tool listing, then its description names the shape of one verdict, `{"fact":1,"kind":"held"}`, with `note` for `drifted` and `clashed`, so a caller need not guess it. Tests: `rd10550b_the_check_report_help_shows_the_verdict_object` in `crates/rup/src/mcp/tests.rs`.

**RD10550c a finished Codex reviewer keeps its session id.** Amends CA2's refusal of a saved-conversation resume. Given a Codex Agent whose turn ended `done` (or that stopped, CA8), then the session id its Terminal's Codex printed is saved with the row (A21 data), `can_resume` is true, and a resume starts `codex resume <session id>` in the saved folder with the same `-c` overrides as CA2, delivering the new prompt once. A Codex Agent that never reported a session id still refuses a resume with CA2's reason. Tests: `rd10550c_a_done_codex_agent_saves_its_session_id`, `rd10550c_a_codex_resume_names_the_saved_session`, `rd10550c_a_codex_agent_without_a_session_id_still_refuses_resume` in `crates/agents/src/codex/tests.rs`.

**RD10550d the terminal state and the conversation state are told apart.** Given an Agent whose Terminal process is running but whose Status is `done`, when `agent.prompt` reaches it, then the prompt is delivered as a new turn, never `BUSY` "Done, not idle"; given a `done` Agent whose program has exited, `agent.resume` and `agent.stop` answer from the saved conversation: resume succeeds when A21 data exists, and `CONFLICT` says "its program is still running" only for a live program and "no saved conversation" only when A21 data is absent, never one for the other. Tests: `rd10550d_a_prompt_to_a_done_agent_with_a_live_terminal_starts_a_turn`, `rd10550d_a_resume_conflict_names_the_state_that_holds` in `crates/agents/tests/scenarios/`.

**RD11831 an Agent whose program has exited reads as exited and resumes plainly.** Found by #11831 (Agent 903: its Terminal printed "Resume this session with: claude --resume …", yet `agent.resume` without a mode answered "program is still running", `agent.prompt` timed out, and only mode `normal` recovered it). Refines RD10550d and #11581. Given an Agent whose current Attempt's program has exited, whether it ended itself (`SessionEnd`, the exit line printed) or the Daemon killed it after its exit keys went unanswered for 5 s, when the Daemon reads the Agent, then it is ended (`ended_by` recorded), its Terminal is not live, and `agent.prompt` answers at once from the saved conversation, never after a 10 s wait; a plain `agent.resume` with no mode starts it again from the saved conversation. An `exit` or `SessionEnd` event from an earlier Attempt never changes the current Attempt's state, and the current Attempt's own exit is never dropped as earlier. Given a program that really runs, a plain `agent.resume` is still `CONFLICT` "its program is still running" (RD10550d). Tests in `crates/agents/tests/scenarios/`, a fake `claude`, no sleep: `rd11831_an_exited_program_reads_as_ended_and_a_plain_resume_starts_it`, `rd11831_an_exit_after_a_killed_stop_marks_the_current_attempt_ended`, `rd11831_a_live_program_still_refuses_a_plain_resume`.

**RD11831b a resumed Agent at rest takes Messages.** Given an Agent resumed from its saved conversation and at rest, when a Message waits for it, then it is delivered as to any Agent at rest; it does not wait for the user to prompt that Agent first. `agent_prompt` to it still answers `waiting` (TS20, NA11693a). Test: `rd11831b_a_resumed_agent_at_rest_takes_a_message_before_any_prompt` in `crates/agents/tests/scenarios/rd11831.rs`.

**RD11831c an Agent whose Engine saved no conversation starts again.** Given a stopped Codex Agent whose session id has no session file under the Codex home, as when its program ended before its first prompt, when `agent.resume` is called, then it starts as a new Attempt with its first order and keeps its name, as a Claude Code Agent without a transcript does, never as a `codex resume` that ends at once. Given a Codex home that cannot be read, then it resumes plainly. Tests: `u8825b_a_resume_with_no_saved_conversation_starts_fresh_with_the_order` in `crates/agents/tests/scenarios/resume/fresh.rs`, `rd11831c_only_a_saved_codex_session_can_be_resumed` in `crates/agents/src/codex/sessions.rs`.

## Observer

Cheap Rust tests only (fake `opencode`, fake `codex`, no network). Mac observation: none; the user reports what they meet on a real review dispatch.

## Policy

Scope is the files named in `Module:` plus `GLOSSARY.md` for any new name. The retry gap and the persisted list are data, not contract shape. No test starts a real `opencode` or `codex`.

Reuse (rule 9): the reused patterns are `model_listing.rs` and the `opencode/` and `codex/` modules; the implementing PR carries the `Reuse:` section.
