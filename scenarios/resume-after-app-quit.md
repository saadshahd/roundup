# A resumed Agent is told an App quit was not the user's interrupt (RAQ)

Module: `crates/agents` (resume). Ids: RAQ1–RAQ2. Work order: [#11762](https://github.com/saadshahd/roundup/issues/11762). Adds no RPC method and no public type (rule 4). Terms: Agent, Context, Terminal (`GLOSSARY.md`).

## Checks on main

1. `crates/agents/src/agent/run.rs`, `RunEnd`: a run's end names `ended_by`; an App quit ends it `app_quit` (`crates/contracts/src/agent.rs`, `EndedBy::AppQuit`).
2. `crates/agents/src/resume.rs`, `Agents::resume_saved` and `launch_resumed`: a resume relaunches the saved conversation and passes the caller's `prompt` through unchanged; nothing reads the stored end.
3. `scenarios/door-resumes-cut-off-jobs.md`, DCR4: a quit and relaunch carries on the cut-off Job with no user input. Claude Code writes "[Request interrupted by user]" into the cut-off turns, and the resumed Agent reads it as the user's stop and waits.

**RAQ1 a resume after an App quit tells the Agent the user did not interrupt it.** Given an Agent whose last end is `ended_by` `app_quit`, when it is resumed (with or without a `prompt`, from a Door's `agent_resume` or the user), then the Agent's first input after the resume carries one line, "roundup quit and ended your last turn; the user did not interrupt you. Go on with your order.", ahead of any `prompt`, and the line is written once per resume. Tests: `raq1_a_resume_after_an_app_quit_tells_the_agent_to_go_on` (`crates/agents/tests/scenarios/`, with a fake Claude; asserts the text the program received for each of the two cases). A Door's line goes to it as a Message (A4452a), and Claude Code can draw its idle title before `SessionStart` and not again; so once a resumed Door's session starts, its own Status is `idle` and its Messages are delivered, while a wake, a digest and `agent.status` still read `working` until the line's turn begins (B56 (a), `scenarios/messages.md`). Tests: `raq1_a_door_cut_off_mid_turn_is_ready_for_the_line_once_its_session_starts` (`crates/agents/tests/scenarios/`), `b56_the_session_start_of_a_prompted_resume_is_not_a_finish` (`crates/agents/src/agent/run.rs`).

**RAQ2 any other end adds no line.** Given Agents whose last end is `user_stop`, `idle`, `host_died` or `guard`, when each is resumed, then no program input carries the RAQ1 line, so a user's own interrupt is still honoured. Test: `raq2_only_an_app_quit_end_adds_the_go_on_line` (same file).

## Gates

Applies P9: the line rides the resume's own first input and starts no extra turn. Policy: delivery uses the existing resume prompt path; a changed `agent_context` shape would need the Contract recipe and is out of scope. This changes no App surface, so no visual Check applies.
