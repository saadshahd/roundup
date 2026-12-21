Payloads recorded from real `codex` (codex-cli 0.174.0) interactive TUI hook runs:

- `session_start.json`, `user_prompt_submit.json`: recorded 2026-12-09 on macOS from an isolated
  interactive `codex` 0.174.0 PTY run (`CODEX_HOME` in a temp folder, `~/.codex` untouched) with
  roundup's `-c hooks.UserPromptSubmit=...` / `hooks.SessionStart=...` overrides. Only local paths
  and UUIDs (`session_id`, `turn_id`) are replaced.
- `stop.json`, `stop_continued.json`: recorded 2026-12-20 on macOS from an isolated `codex exec`
  0.177.4 run with a `-c hooks.Stop=...` override whose hook answered
  `{"decision":"block","reason":…}` to the first Stop: the first Stop, then the Stop that ends the
  continued turn (same `turn_id`, `stop_hook_active` true). Only local paths and UUIDs are replaced.
