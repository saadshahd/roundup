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

**OP1 The plugin's socket.** Given an OpenCode launch, then the plugin listens on `<TMPDIR>/rup-oc/<16 hex of the plugin folder's path>.sock`, a name rupd recomputes at any time, a restart included; rupd makes `rup-oc` with mode 0700, and the plugin sets the socket to 0600. rupd connects only when `rup-oc` is a real folder no one else can open: a symlink or a group- or world-open mode counts as no plugin. A path over 103 bytes gives the plugin no socket and the Agent typed delivery only. Tests: `op1_the_socket_name_is_stable_per_plugin_folder_and_refused_when_too_long`, `op1_a_symlinked_or_shared_socket_folder_is_never_used`.

**OP2 Each Message alone, delivered only on OpenCode's word.** Given Messages a typed delivery would take now (TG5's readiness), then rupd hands each to the plugin alone, in queue order, as its own header and body; it is delivered only when the plugin answers `{"ok":true,"id":"msg_rup_<session>_<Message id>"}`, the id OpenCode returned for it. Tests: `op2_only_an_ok_with_the_messages_own_id_acknowledges_it`, `op2_each_message_goes_to_the_plugin_alone_in_queue_order`.

**OP3 Fail open to typing.** Given no plugin listening (OpenCode 1.x, not yet started, exited, or no socket under OP1), then the Messages it has not taken go the typed way one per idle (AX11230d), under TG2–TG6; the rest wait `the receiver is busy`. A socket folder rupd cannot make private never fails the launch: the plugin starts without a socket. Tests: `op3_what_the_plugin_does_not_take_is_typed_one_per_idle`, `op5_no_listener_is_absent_and_a_silent_plugin_is_unacked_in_time`, `op3_a_symlinked_socket_folder_still_launches_with_typing_only`.

**OP4 One id per Message, and no echo.** Given a hand-over, then the plugin sends it under `msg_rup_<its session without ses_>_<Message id>`, its own last-seen session first, else the session rupd saved; a second hand-over of the same Message in that session sends the same id, so OpenCode keeps one message. The plugin's `prompt` hook never signals a message whose id starts `msg_rup_`, so rupd never reads its own Message as the user's prompt (TG4). Test: `op4_the_plugin_sends_each_message_under_one_id_and_never_echoes_it` (`node` on the written plugin with a stand-in `ctx`).

**OP5 A failing plugin is off for the Attempt.** Given a plugin that answers with an error, answers anything but OP2's acknowledgement, or answers nothing within 2 s, then that Message waits `typed; waiting for the receiver to start its turn` and is confirmed by a late turn start or resent once under TG10; the Messages after it wait `the receiver is busy`; and the plugin gets no Message for the rest of that Attempt, so they go the typed way. Tests: `op5_no_listener_is_absent_and_a_silent_plugin_is_unacked_in_time`, `op5_an_unacked_handover_awaits_its_receipt_and_types_nothing`, `op5_an_unacked_plugin_is_off_for_the_rest_of_the_attempt`.

**OP6 Only a ready OpenCode Agent.** Given an Agent on another Engine, or an OpenCode Agent that is working, blocked, starting, closing or ended, then rupd opens no connection to a plugin. Test: `op6_only_a_ready_opencode_agent_is_handed_a_message`.

Policy: a hand-over runs on a blocking thread off the async runtime, one short connection per Message, and adds nothing to the keystroke path. Not measured: a hand-over while OpenCode shows a permission prompt (OP6 never makes one), and OpenCode 1.x, which ignores the default export and so gets typed delivery.

## Codex Stop hand-over (CH1–CH6)

A Codex Agent's Messages that wait while it works go to Codex at its turn's end through its Stop hook, so they never touch the user's draft; typing under TG2–TG14 stays the fallback when Codex is idle or the channel is off. These clauses are rules D1, D7–D10 and D13 of the same Pad, for Codex; the batch, acknowledgement and resend code is engine-blind, so agy's route adds only its own payload reading. Vendor facts, Codex 0.177.4, measured on 2026-12-20: a Stop hook that prints `{"decision":"block","reason":R}` continues the same turn with R as its input and leaves the user's draft in the box; the Stop that ends that continued turn carries the same `turn_id` with `stop_hook_active` true; a failing Stop hook does not block the stop.

**CH1 The Stop hook.** Given a Codex launch, then Codex runs `rup stop-handover <agent>` as its first Stop hook, trusted like its other hooks; rupd reads a Stop only from that Agent's running Attempt. Tests: `ch1_the_launch_wires_the_stop_hook_with_its_trust`, `ch1_ch5_codex_reads_its_recorded_stop_payloads`, `ch1_only_a_running_codex_attempt_reads_its_stop`.

**CH2 One hand-over per Stop.** Given a Stop, then every Message typed delivery would take now (TG5's readiness and admission), in queue order, goes in one reason under the typed headers, and waits `handed at the turn's end; waiting for the receiver to take it`; with none, the hook prints `{}` and Codex stops. Test: `ch2_a_stop_hands_every_queued_message_in_one_reason_or_lets_it_stop`.

**CH3 Delivered only on Codex's word.** Given a hand-over, then its Messages are delivered when the next Stop carries the same turn with `stop_hook_active` true, even if a typing past CH4's grace cleared their flight; any other next Stop leaves them unacknowledged, and that Stop's hand-over resends each once with `, resent`, then holds it `typed once, never confirmed` (TG10). Tests: `ch3_only_the_same_turn_continued_acknowledges_a_handover`, `ch3_the_engines_word_delivers_even_after_a_failed_retyping`.

**CH4 Typing waits for the acknowledgement.** Given a handed Message, then typed delivery skips it for two minutes in that Attempt; after that, or in a new Attempt or after a rupd restart, typing resends it once under TG10. Test: `ch4_typing_skips_a_handed_message_until_the_grace_ends`.

**CH5 A changed payload turns the channel off.** Given a Stop payload without `turn_id` or a boolean `stop_hook_active`, then the hook prints `{}` and the Stop hand-over is off for the rest of that Attempt, so Messages go the typed way. Tests: `ch1_ch5_codex_reads_its_recorded_stop_payloads`, `ch5_a_malformed_stop_turns_the_channel_off_for_the_attempt`.

**CH6 Fail open in 2 s.** Given no rupd, a refused call or no answer within 2 s, then `rup stop-handover` prints `{}` and exits 0, so Codex stops as it would without roundup and the Messages stay queued. Test: `ch6_no_daemon_or_a_silent_one_prints_empty_in_time`.

**CH7 An interrupted hand-over is resent once, never lost.** Vendor fact, Codex 0.177.4, measured on 2026-12-21 (`crates/agents/src/codex/recorded/interrupted.json`): Esc during a continued turn fires no Stop and keeps the user's draft in the box; the user's next prompt starts a new turn whose Stop is not continued. Given a hand-over its turn's Stop never confirmed, then its Messages wait unacknowledged, typing them waits on the user's draft (TG2), and the next turn's Stop resends each once with `, resent` (CH3). Test: `ch7_an_interrupted_continued_turn_sends_no_stop_and_the_next_stop_is_a_new_turn`.

Policy: the hook sends rupd only the payload's top-level booleans, numbers and strings of 64 bytes or fewer; nothing runs on the keystroke path. Not measured: how Codex merges a block reason with another Stop hook's.
## agy Stop hand-over (AH1–AH4)

An agy Agent's Messages that wait while it works go to agy at its turn's end through its Stop hook, under the same engine-blind batch, acknowledgement and resend rules as Codex (CH2–CH4, CH6); typing under TG2–TG14 stays the fallback. These clauses add only what agy reads and answers. Vendor facts, agy 1.6.1, measured on 2026-12-20 (`crates/agents/src/agy/recorded/stop*.json`): a Stop hook that prints `{"decision":"continue","reason":R}` continues the turn with R as its input and keeps the user's draft; the Stop that ends that continued turn carries the same `conversationId` with `continuationActive` true; agy sends no turn id.

**AH1 agy's turn and continue flag.** Given an agy Stop payload, then its turn is `conversationId` and it is continued when `continuationActive` is true. Tests: `ah1_ah2_agy_reads_its_recorded_stops_and_continues_with_the_reason`, `ah1_a_running_agy_attempt_reads_its_stop_through_agys_adapter`.

**AH2 agy's continue answer.** Given a hand-over, then agy's hook prints `{"decision":"continue","reason":R}`. Test: `ah1_ah2_agy_reads_its_recorded_stops_and_continues_with_the_reason`.

**AH3 Malformed or failed Stops.** Given a Stop without `conversationId`, with a `conversationId` that is not a UUID, or without a boolean `continuationActive`, then it is malformed and the Stop hand-over is off for the rest of the Attempt (CH5's per-Attempt breaker). Given a Stop with `terminationReason` `ERROR`, or a payload that is not a Stop, then it hands nothing over and its Messages wait for typing. Test: `ah3_a_stop_without_its_fields_is_malformed_and_others_hand_nothing`.

**AH4 One payload, Signal first.** Given an agy launch, then its Stop hook reads the payload once, sends it to `rup signal` with that output dropped, then to `rup stop-handover`, both with the launch's `ROUNDUP_ATTEMPT`; the hook prints only the hand-over's answer, or `{}` when that answer is empty. Test: `ah4_the_stop_hook_signals_then_answers_with_the_hand_over`.

**AH5 Only a turn's first model call is the user's submit.** Vendor fact, agy 1.6.1, measured on 2026-12-21 (`crates/agents/src/agy/recorded/later_calls.json`): agy fires `PreInvocation` before every model call of a turn with the turn's `lastUserInput`, `invocationNum` 0 for the first and counting up after it, a Stop hook's continuation included; Enter on a permission prompt leaves the user's draft in the box. Given a `PreInvocation` with `invocationNum` above 0, then it starts work but is no submit, so TG4 keeps the draft held. Test: `ah5_only_a_turns_first_model_call_is_the_users_submit`.
