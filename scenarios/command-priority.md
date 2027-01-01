# Commands an Agent runs get the CPU after everything else on the Mac (LPC)

Module: `crates/agents` (`src/claude_code/launch/`, each Engine's launch) and `scenarios/`. Ids: LPC1–LPC5. Work orders: [#13501](https://github.com/saadshahd/roundup/issues/13501), [#13511](https://github.com/saadshahd/roundup/issues/13511). Terms: Agent, Engine, Daemon, Terminal (`GLOSSARY.md`). Adds no RPC method, no public type and no setting (policy). Rule 7 holds. AMG9 holds: no reader on a tick.

A command is any process an Agent's Engine starts to run a tool call (a shell, a build, a test, a browser), with every process it starts in turn. Lowering means a higher `nice` value than the Agent's own process, set where the command starts so the command and its children inherit it. Nothing is stopped, paused, queued or count-limited, and macOS's background class (`QOS_CLASS_BACKGROUND`, `taskpolicy -b`) is not used.

**LPC1 an Agent's commands run at a lower priority.** Given an Agent started through the real launch path of each Engine roundup starts, with a stub Engine that runs a command which starts a child, when the command runs on this Mac, then the command and its child each read a `nice` value higher than the Agent's own process (real priorities read through `getpriority`), and every process the launch marks with `ROUNDUP_AGENT` that is not a command keeps the Agent's value. Test: `lpc1_commands_and_children_run_below_the_agent` in `crates/agents/tests/lpc.rs`.

**LPC2 everything else keeps its priority.** Given the same launch, when the Agent's own process, the Daemon, the App and a Terminal process are read, then each holds the `nice` value it held before this scenario, and the launch changes the priority of no process that is not a command. Test: `lpc2_agent_daemon_and_terminal_keep_their_priority` in `crates/agents/tests/lpc.rs` (the Agent's process and a Terminal started by the launch; the Daemon and App by policy, since no code path here touches them).

**LPC3 the user's own work goes first.** Given every core busy with Agents' commands, when a normal-priority process runs, then it gets the CPU ahead of them; given cores free, when a command runs, then it finishes within 10% of the time it took before this scenario. Observer: run by hand or in `just perf` (`docs/perf.md`), never as a required check on a shared CI machine; policy.

**LPC4 a command that cannot be lowered still runs.** Given a launch whose priority cannot be lowered (an injected refusal), when the command starts, then it runs at the Agent's own priority, exits with its own status, and the Daemon log holds one line naming the Agent and the error, once per command. Test: `lpc4_a_refused_priority_still_runs_the_command_and_logs_once` in `crates/agents/tests/lpc.rs`.

**LPC5 every Engine's commands run lower, not only Claude Code's.** Given an Agent started through the real launch path of Codex, of OpenCode and of Agy, each with a stub Engine that runs a command which starts a child, when the command runs on this Mac, then for each Engine the command and its child read a `nice` value higher than the Agent's own process, and the Agent's own process keeps its value; given an injected refusal on any of them, then LPC4 holds for that Engine. Test: `lpc5_codex_opencode_and_agy_commands_run_below_the_agent` in `crates/agents/tests/lpc.rs`, one case per Engine.

## Verification

| Command | Pass | Failure row, one per failure |
|---|---|---|
| `cargo nextest run -p agents -E 'test(lpc)'` | exit 0, LPC1, LPC2, LPC4 and LPC5's tests selected | command, exit code, failed test or missing selection |
| `cargo nextest run -p agents -E 'test(amg)'` | exit 0, AMG1–AMG13 still pass | command, exit code, failed test |
| `loop/rules.sh scenario-ids` | exit 0 | command, exit code, duplicate heading |
| `loop/rules.sh vocab` | exit 0 | command, exit code, offending name |
