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
