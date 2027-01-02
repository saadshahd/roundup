Payloads recorded from real `codex` (codex-cli 0.174.0) interactive TUI hook runs:

- `session_start.json`, `user_prompt_submit.json`: recorded 2026-12-09 on macOS from an isolated
  interactive `codex` 0.174.0 PTY run (`CODEX_HOME` in a temp folder, `~/.codex` untouched) with
  roundup's `-c hooks.UserPromptSubmit=...` / `hooks.SessionStart=...` overrides. Only local paths
  and UUIDs (`session_id`, `turn_id`) are replaced.
- `stop.json`, `stop_continued.json`: recorded 2026-12-20 on macOS from an isolated `codex exec`
  0.177.4 run with a `-c hooks.Stop=...` override whose hook answered
  `{"decision":"block","reason":…}` to the first Stop: the first Stop, then the Stop that ends the
  continued turn (same `turn_id`, `stop_hook_active` true). Only local paths and UUIDs are replaced.
- `interrupted.json`: recorded 2026-12-21 on macOS from an interactive `codex` 0.177.4 PTY run
  whose Stop hook blocked the first Stop with `Run the shell command sleep 25…`; the user typed
  a draft, pressed Esc during the continued turn (no Stop fired, the draft stayed), then Enter.
  Only local paths and UUIDs are replaced.
- `turns.json`: recorded 2026-12-26 on Linux from interactive `codex` 0.179.0 PTY runs under the
  Status bench (`bench/status`, a pretend model) with a hook on every event: a subagent's start, tool
  call and stop, a question call and its accepted answer, and the Stop of a proposed plan. Local paths
  and UUIDs are replaced and the model's name is left out.
