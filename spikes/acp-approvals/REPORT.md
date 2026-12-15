# OpenCode 2.5.1 ACP typed-permission spike (macOS, 2026-12-15)

Evidence record for "optional ACP: typed approvals beside PTYs, with no relay". It changes no product code and no recorded policy; `scenarios/opencode.md`'s "acp not candidates (policy)" line and `docs/control-channel.md` stand until the user decides on the evidence here. It answers, with a real vendor binary: can an engine run beside its TUI/PTY mode with the permission request arriving as typed protocol data and the answer returning over the same connection with no keystrokes?

Setup: `opencode acp` (OpenCode 2.5.1, from `opencode --version`) as a child of the driver over stdin/stdout pipes, cwd a throwaway git repo (`<acp-spike>/proj`; local paths, not kept). The user's own OpenCode config/login applies; the launch env adds only `OPENCODE_CONFIG_CONTENT = {"permission": {"edit": "ask", "bash": "ask"}}`, so every edit and shell command asks (same inline-config channel the OpenCode Adapter documents, OA2). `TERM` is removed for the ACP child. 6 OpenCode starts (4 ACP, 2 PTY; r0/r1/r2/r2b/r3, t1, t1b/t1c aborted drivers). Model was the user's configured one; model turns: one tiny prompt per ACP run. Raw run files in `runs/` (`.raw` direction-tagged timed lines, `.jsonl` parsed) hold local paths and raw ANSI frames and are not kept.

Scripts: `acp_run.py` (ACP client: initialize → session/new → session/prompt, answers `session/request_permission` per run script), `tui_run.py` (own PTY driver, answers terminal capability queries, records OSC 7501, answers the dialog by keystroke).

## A1 transport and handshake (runs/r0.*)

`opencode acp` speaks JSON-RPC 2.0, one message per newline, no Content-Length framing. `initialize` with `protocolVersion: 1` and an empty `clientCapabilities` was accepted; the reply named `agentInfo {name: "OpenCode", version: "2.5.1"}`, `protocolVersion: 1`, `loadSession: true`, `sessionCapabilities {list, resume, fork, close, delete, additionalDirectories}`, `mcpCapabilities {http: true}`, `authMethods [{id: "opencode-login"}]`, and `_meta {steering: {supported: true}, "opencode/child-session-updates": true}` (runs/r0.raw). `session/new {cwd, mcpServers: []}` returned `sessionId` (OpenCode's own `ses_…` id). A `session/prompt` turn ended with `stopReason: "end_turn"`; the stream carries `session/update` notifications: `agent_thought_chunk`, `agent_message_chunk`, `tool_call`/`tool_call_update`, `session_info_update` (auto title), `available_commands_update`, `usage_update`, `plan`-style updates absent.

finding 1: OpenCode 2.5.1's ACP mode is a full agent conversation over pipes beside its TUI; the session stream is structured and typed end to end (runs/r0.jsonl).

## A2 the typed permission request (runs/r1.jsonl)

Prompt: create a file with a shell command. The Agent sent, as a request the client must answer:

```json
{"method": "session/request_permission", "params": {
  "sessionId": "ses_…",
  "toolCall": {"toolCallId": "call_1710…", "name": "shell",
               "title": "touch spike.txt && echo hi > spike.txt",
               "kind": "execute", "status": "pending",
               "locations": [{"path": "<proj>"}],
               "rawInput": {"command": "touch spike.txt && echo hi > spike.txt",
                            "cwd": "<proj>"}},
  "options": [
    {"optionId": "once",   "kind": "allow_once",   "name": "Allow once"},
    {"optionId": "always", "kind": "allow_always", "name": "Always allow"},
    {"optionId": "reject", "kind": "reject_once",  "name": "Reject"}]}}
```

finding 2: the request carries the full operation (tool name, full command, cwd, affected location) and typed options with kinds, so a UI can draw the decision from data alone; the tool call had already been announced `pending` 3 ms earlier and stays so while unanswered (runs/r1.jsonl).

## A3 answer over the protocol, no relay (runs/r1.jsonl)

The driver replied `{"outcome": {"outcome": "selected", "optionId": "once"}}` 62 ms after the request arrived. The tool call then went `in_progress` → `completed` 9–75 ms after the answer; the turn continued (model read the file, replied "done", `stopReason: "end_turn"`); `spike.txt` existed after the run.

finding 3: the answer travels as the JSON-RPC result on the same connection; nothing is typed anywhere. Hold case (r3): the driver let the request wait 8.000 s unanswered — the tool call stayed `pending`, nothing else arrived meanwhile, and the answer at +8.0 s still ran the tool 9 ms later, the turn ending normally. No timeout or desync observed at 8 s.

## A4 reject (runs/r2b.jsonl)

Reply `optionId: "reject"`: the tool call went to `status: "failed"` ~4 ms after the answer, the turn ended at once with `stopReason: "cancelled"`, and no agent message followed. `spike.txt` did not exist after the run (project cleaned first; r2's earlier copy came from r1, a driver mistake in project choice, not vendor behaviour).

finding 4: reject ends the turn like an Esc, not a deny-with-message like Claude Code's PermissionRequest hook (finding 14/15 of `spikes/hooks-permission/REPORT.md`); the model is not told a reason (NOT OBSERVED whether a message can ride a reject — the ACP schema carries none).

## A5 no-relay evidence

The ACP child's controlling terminal reads `??` (`ps -o tty=`; recorded as `meta` in each run), stdin/stdout are subprocess pipes by construction, and the driver's only writes are JSON-RPC lines. In the PTY run the same task needed two keystroke relays: the prompt text + Enter into the TUI, and Enter into the dialog.

## A6 beside the PTY (runs/t1d.*)

Same prompt, same permission config, `opencode <proj> --standalone` in a real PTY (own driver; answers DSR/DA/XTVERSION/OSC-10/11 capability queries — without them the TUI paints its frame and waits). Sequence: prompt typed + Enter at +20 s → OSC 7501 `state=blocked:kind=permission:id=ses_…:title=<base64 "Create spike.txt with hi">:msg=<base64 "Permission needs input">` at +26.6 s → on-screen dialog `$ touch spike.txt && echo hi > spike.txt` with options `Allow once   Always allow   Reject` → Enter keystroke at +8 s after blocked → tool ran, `spike.txt` created, turn ended. `t1.osc.jsonl` and `t1d.osc.jsonl` hold the reports; `runs/t1*.timeline.txt` the timings.

finding 5: today's path surfaces the same decision three times removed — pixels in the TUI, a base64 summary in OSC 7501 (`kind=permission`), a label on the Rail row — and both the prompt and the answer are keystrokes. The ACP path carries the same options (A2's names are the TUI's labels verbatim) as data with the answer returning typed.

finding 6: the OSC 7501 report carries the OpenCode session id (`id=ses_…`), the same id-space `session/new` returns; a future adapter could join the two channels by id (NOT OBSERVED further).

## Summary (8 lines)

1. `opencode acp` beside the TUI works on OpenCode 2.5.1: full session over pipes, typed stream, structured permission request, typed answer (r0, r1, r3).
2. Typed approval with no relay is proven end to end: request → 8 s hold → typed allow → tool ran in 9 ms → turn continued (r3).
3. Reject is typed too, but ends the turn `cancelled` with no message to the model (r2b) — different vendor semantics from Claude Code's hook deny.
4. Beside it, the PTY/TUI path answers the same three options by keystrokes and signals only through OSC 7501 `blocked:kind=permission` with base64 title/msg (t1d).
5. `allow_always` ("Always allow") and its persistence were NOT exercised (cost); neither was `session/load`/resume, edit (kind: edit) requests, multi-option rejects, a second concurrent request, or a client that answers `cancelled`.
6. ACP `session/update` includes `usage_update` records; P14 bars reading cost/tokens, so any future adapter must drop them at the boundary (recorded here only as a warning).
7. Friction observed on the spike side only: OpenCode's TUI stalls without terminal query replies (t1b/t1c), unrelated to ACP.
8. All processes this spike started were exited/killed; the throwaway project's only state is `.git` and (from t1d) `spike.txt`, both under the session temp dir.

Daemon consequence if the user takes this to product work: an OpenCode-over-ACP Adapter is the one engine seam where a typed approval can answer directly over an open protocol (P15) without a fourth `AgentAdapter` seam beyond swapping the transport for the launch/inject/reap trio (P4 gate to re-answer there); the permission request and its answer would need a contract surface the repo removed with #3564, and P3's "the user answers in the requesting Agent's Terminal" would need an amendment for engines run without a TUI.
