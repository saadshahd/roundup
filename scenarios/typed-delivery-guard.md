# Typed delivery never types onto the user's text

A Message to an Agent without an inbox (agy, Codex, OpenCode) is typed into its Terminal. These clauses keep that typing off the user's own unsent text and off a prompt the Agent shows. They are rules D2–D6, D10 and D14 of the Pad [Delivery Rules and Engine Channel Checks](roundup://pad/Delivery%20Rules%20and%20Engine%20Channel%20Checks?project=meta-harness-669a68e0f95137e9), approved by the owner on 2026-12-20; `TG` ids avoid `scenarios/daemon.md`'s D ids. The state model, checked over every order of events, is `crates/messages/spec/TypedDelivery.tla`.

Terms: a Terminal's **typed draft** (`terminal::Draft`) is `clear`, `open` (the user typed and has not submitted) or `unknown` (no record says).

**TG2 A Message is typed only into a clear input line.** Given a Message typed to an Agent, then rupd writes it only when, at its turn in the Terminal's input queue, the typed draft is `clear` and the user's last key is at least 3 s old; otherwise nothing is written and the Message waits `waiting on your draft` until the failure sweep or the Agent's next turn end tries again. The typed draft is saved in the Agent's owner record on its two changes (open, clear), so a restarted rupd reads it back; with no saved record it is `unknown`, which holds like `open`. Test: `tg2_gate_each_condition` (`crates/terminal/src/draft.rs`), each condition flipped alone, and the restart cases.

**TG3 Only the user's input opens the draft.** Bytes the user's side sends from a key, a paste or an IME commit open it. Mouse and focus reports and the terminal's replies to the program's queries do not. Test: `tg3_count_ignores_reports`.

**TG4 Only a confirmed submit clears the draft.** The draft clears when the program's prompt hook reports text rupd did not type, after the user's last key was Enter. Esc, Ctrl-C, Ctrl-U, a bare Enter or a key after Enter leave it open. Test: `tg4_reset_on_confirmed_submit_only`.

**TG5 Nothing is typed while the Agent asks.** Given an Agent that turns `blocked` or `needs-you` while a Message waits in its input queue, then none of the Message's bytes are written and it waits `the receiver is busy`. Test: `tg5_blocked_never_typed` (`crates/agents/src/asks/readiness_tests.rs`).

**TG6 One write, user keys after it.** A Message's paste and Enter are one input-queue effect; user keys that arrive while it runs land after it, and the next Message then waits on the draft they opened. Test: `tg6_user_keys_after_effect` (`crates/terminal/src/input.rs`).

**TG10 A lost typing is retried once, marked.** Given a typed Message still in flight with no receipt record, as after a rupd restart or a new Attempt, then it is typed once more with `, resent` in its header; lost again, it waits `typed once, never confirmed` and is never typed a third time. Amends DCL1b (c), whose note now means a note already typed twice. Test: `tg10_unacked_requeued_once` (`crates/messages/src/note_inbox.rs`).

**TG14 Every waiting Message says why.** A typed Message waits under one of: `typed; waiting for the receiver to start its turn` (Sending), `the receiver is busy` (Waiting for turn end), `waiting on your draft` (Waiting on your draft), or `typed once, never confirmed`. Policy: the App's `Resent` label and its `Send now — I cleared it` action come in the next PR.

## OpenCode plugin delivery (OP1–OP6)

An OpenCode Agent's Messages go through its plugin, not its Terminal, so they never touch the user's draft; typing under TG2–TG14 stays the fallback. These clauses are rules D1, D9, D11, D12 and D13 of the same Pad, for OpenCode only; Codex and agy come in the next PR. Vendor facts, OpenCode 2.5.1, measured on 2026-12-20: a plugin's `ctx.session.prompt({sessionID, id, text, delivery: "queue"})` lands idle or after a running turn and leaves the user's draft in the box; an id must start `msg_`, must be new across every session OpenCode keeps, and the same id sent twice gives one message; the `prompt` hook's event carries the `messageID`.

**OP1 The plugin's socket.** Given an OpenCode launch, then the plugin listens on `<TMPDIR>/rup-oc/<16 hex of the plugin folder's path>.sock`, a name rupd recomputes at any time, a restart included; rupd makes `rup-oc` with mode 0700 and refuses a symlink there, and the plugin sets the socket to 0600. A path over 103 bytes gives the plugin no socket and the Agent typed delivery only. Test: `op1_the_socket_name_is_stable_per_plugin_folder_and_refused_when_too_long`.

**OP2 Each Message alone, delivered only on OpenCode's word.** Given Messages a typed delivery would take now (TG5's readiness), then rupd hands each to the plugin alone, in queue order, as its own header and body; it is delivered only when the plugin answers `{"ok":true,"id":"msg_rup_<session>_<Message id>"}`, the id OpenCode returned for it. Tests: `op2_only_an_ok_with_the_messages_own_id_acknowledges_it`, `op2_each_message_goes_to_the_plugin_alone_in_queue_order`.

**OP3 Fail open to typing.** Given no plugin listening (OpenCode 1.x, not yet started, exited, or no socket under OP1), then the Messages it has not taken go the typed way in one write, under TG2–TG6. Tests: `op3_what_the_plugin_does_not_take_is_typed_in_one_write`, `op5_no_listener_is_absent_and_a_silent_plugin_is_unacked_in_time`.

**OP4 One id per Message, and no echo.** Given a hand-over, then the plugin sends it under `msg_rup_<its session without ses_>_<Message id>`, its own last-seen session first, else the session rupd saved; a second hand-over of the same Message in that session sends the same id, so OpenCode keeps one message. The plugin's `prompt` hook never signals a message whose id starts `msg_rup_`, so rupd never reads its own Message as the user's prompt (TG4). Test: `op4_the_plugin_sends_each_message_under_one_id_and_never_echoes_it` (`node` on the written plugin with a stand-in `ctx`).

**OP5 A failing plugin is off for the Attempt.** Given a plugin that answers with an error, answers anything but OP2's acknowledgement, or answers nothing within 2 s, then that Message waits `typed; waiting for the receiver to start its turn` and is confirmed by a late turn start or resent once under TG10; the Messages after it wait `the receiver is busy`; and the plugin gets no Message for the rest of that Attempt, so they go the typed way. Tests: `op5_no_listener_is_absent_and_a_silent_plugin_is_unacked_in_time`, `op5_an_unacked_handover_awaits_its_receipt_and_types_nothing`, `op5_an_unacked_plugin_is_off_for_the_rest_of_the_attempt`.

**OP6 Only a ready OpenCode Agent.** Given an Agent on another Engine, or an OpenCode Agent that is working, blocked, starting, closing or ended, then rupd opens no connection to a plugin. Test: `op6_only_a_ready_opencode_agent_is_handed_a_message`.

Policy: a hand-over runs on a blocking thread off the async runtime, one short connection per Message, and adds nothing to the keystroke path. Not measured: a hand-over while OpenCode shows a permission prompt (OP6 never makes one), and OpenCode 1.x, which ignores the default export and so gets typed delivery.
