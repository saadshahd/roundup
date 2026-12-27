Payloads, plugin observations and OSC 7501 sequences of agy hooks and PTY output:

- `session_start.json`, `pre_invocation.json`, `post_invocation.json`, `stop.json`: recorded
  2026-12-07 from real `agy` 1.5.25 `-p` runs with roundup's launch `hooks.json` (one turn, no
  tool). `Stop` with `terminationReason: ERROR` is derived from `stop.json` in tests.
- `moo_skills.txt` and `moo_hooks.json`: recorded 2026-12-09 from isolated real `agy` 1.5.27
  sessions with roundup's launch `.agents/plugins.json` pointing at `.agents/moo` (unpacked from
  `moo.json.gz` at `61acbbec9`): `/skills` lists all four bundled plugins (`hold`, `hope`, `hunch`,
  `sound`) from `.agents/moo/<plugin>`, and the `PreInvocation` transcript entries record `hope`'s
  reach and memory hooks and `hunch`'s asks hook running in that session. Only paths are replaced.
- `permission_prompt.json`, `ask_question.json`, `permission_cancelled.json`, `routine_tool.json`,
  `startup_auth_flash.json`, `mcp_permission.json`, `file_create_permission.json`: recorded
  2026-12-09 from real `agy` 1.5.27 interactive PTY runs with roundup's launch `hooks.json` and
  OSC 7501 enabled (`mcp_permission.json` covers MCP tool approval `Allow calling this tool?`;
  `file_create_permission.json` covers outside-workspace file creation `Allow creation of this
  file?`). Each file lists the exact OSC 7501 bodies (BEL-terminated on the wire) and hook
  payloads in arrival order, with only local paths and the conversation id replaced.
- `later_calls.json`: recorded 2026-12-21 from real `agy` 1.6.1 interactive PTY runs with a
  logging `hooks.json`, the `PreInvocation` and `Stop` payloads in arrival order. `permission`:
  the user typed `abc`, then pressed Enter on a `Run this command?` prompt; the next model call
  repeats the first `lastUserInput` with `invocationNum` 1 while `abc` stays in the box.
  `continued`: a Stop hook answered `{"decision":"continue",…}`; the continued model call has
  `invocationNum` 1 and the same `lastUserInput` (that run's Stops ended in `ERROR` as the
  account ran out of credits; an earlier clean run gave the same fields). Only local paths and
  the conversation id are replaced.
- `turns.json`: recorded 2026-12-26 from real `agy` 1.6.3 inside roundup, against a pretend
  model: every OSC 7501 body and every `SessionStart`, `PreInvocation` and `Stop` payload in
  arrival order, and beside each `Stop` the last line its transcript held at that moment
  (`last`). `esc_typed`: the user typed Escape during a command; no `Stop` follows.
  `subagents_ask`: two subagents ask for permission, and their own hooks arrive too.
  `closing_question`: a turn that ends in a question, then the answer. Recorded 2026-12-27, with
  each `PostToolUse` too: `question_over_background`, a question asked and answered while a
  background command runs, and `question_over_subagent`, the same while a subagent runs and asks
  for permission before the answer. Local paths and ids are replaced and the model's name is left
  out.
