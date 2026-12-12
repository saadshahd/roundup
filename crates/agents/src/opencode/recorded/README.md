Plugin payload recorded 2026-12-12 from a real `opencode` 2.5.1 interactive TUI run
(`opencode <cwd> --standalone`, first prompt typed) with roundup's launch plugin:

- `prompt.json`: exact `{type, prompt}` payload piped to `rup signal` by the plugin's
  `ctx.session.hook("prompt")`; `prompt` is the hook's `event.prompt`.
