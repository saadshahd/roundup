# A finished child can always report its result (RS9995)

Module: `crates/rup`, with `crates/rupd` and `crates/messages`. Ids: RS9995a–RS9995c. Acceptance for #9995. Adds no RPC method, contract type or domain term.

## Checks on main

1. `scenarios/messages.md`, heading **B1 send**: the bound of 32 pending Messages and its `CONFLICT`.
2. `scenarios/mcp.md`, headings **M3 no Daemon, no hang** and **M9949 a restarted Daemon keeps the live Agents' tools and Terminals**: the shim's fresh connection per call, and the old-socket service after a restart.
3. `crates/messages/src/send.rs`, the `pending Messages` refusal that RS9995a narrows.
4. `crates/rup/src/mcp.rs`, `Gone::Unreachable`, the text RS9995b and RS9995c narrow.

## Scenarios

**RS9995a a full receiver names its way out.** Given Agent `r` with 32 pending Messages that are not pushed digests (B1), when an Agent sends `r` a 33rd, then the call is `CONFLICT` as B1 says, nothing is stored, and the message names the receiver by its Rail name and the bound, and says the receiver is not reading, with its Status. The sender's own `message_report` for its Attempt (`message.report`) is not a Message to `r` and is never refused by this bound. Tests: `rs9995a_a_full_receiver_refuses_with_its_name_and_status` in `crates/messages`; `rs9995a_a_report_is_accepted_while_the_door_has_32_pending` in `crates/rupd/tests` (a Door with 32 pending Messages, a child's `message.report` succeeds).

**RS9995b a socket file removed under a live Daemon is restored.** Given a running Daemon whose socket file is deleted from disk (a temporary-directory cleaner or another process), when the next 5 seconds pass or a tool call arrives, then the Daemon binds a socket again at the same path, the live shim's next tool call succeeds as the same Agent with no restart of the shim, and no Agent, Terminal or Message changes. Tests: `rs9995b_a_deleted_socket_file_is_rebound_at_the_same_path` in `crates/rupd/tests`, and `rs9995b_the_next_tool_call_reaches_the_rebound_daemon` in `crates/rup/tests/mcp.rs`, over real Daemons on temp sockets.

**RS9995c a tool failure names its cause and the next step.** Given `rup mcp <agent-id>` whose Daemon cannot be reached, when a tool is called, then the tool error holds `no Daemon at <path>`, whether the path no longer exists or exists and refuses connections, and a second line saying whether the Daemon is gone or the socket file is: `socket file missing` or `Daemon not answering`. The shim keeps serving, and the first later call after the Daemon returns succeeds (M5179). Test: `rs9995c_the_tool_error_tells_a_missing_socket_from_a_dead_daemon` in `crates/rup/tests/mcp.rs`.

Observer (policy): `cargo nextest run -p rup -p rupd -p messages`; exit 0 means every then-clause holds. The cause of the first report (rupd restart, crash, or a cleaned socket path) is unknown; RS9995b covers the cleaned path, and M9949 covers a restart. A crash is the user's `shell.log` to read, so it names no test.
