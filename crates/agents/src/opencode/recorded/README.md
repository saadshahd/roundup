Plugin payloads recorded 2026-12-09 from isolated real `opencode` 1.16.2 interactive TUI runs
(`opencode <cwd> --prompt "Fix the refresh race in token.ts"`) with roundup's launch
`plugins/roundup.js`:

- `chat_message.json`: exact `{type, input, output}` payload piped to `rup signal` by the
  `chat.message` plugin hook.
- `session_created.json`, `session_updated.json`: exact `event` hook payloads observed beside
  `chat.message` in the same session.

Only local paths, session/message/part/event ids and zero usage fields are sanitized.
