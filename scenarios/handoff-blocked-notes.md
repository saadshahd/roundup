# A reply cancels a stale blocked digest, a continuation inherits open Todos, Agent refs are positional, and a delivery stays apart from user typing (HB1–HB4)

Module: `crates/messages` (queued digests), `crates/agents` (`handoff.rs`), `crates/rup` (`src/cli.rs`, `todo assign`, `terminal read`), `crates/rupd`. Ids: HB1–HB4. Work order: [#11224](https://github.com/saadshahd/roundup/issues/11224). Extends the successor handoff of `scenarios/successor-handoff.md` and the owner forms of OW1 (`scenarios/todo-owner-errors.md`).

**HB1 a delivered reply drops the child's queued blocked digest.** Given child C that sent a question Message and a queued `[blocked]` digest about C for its parent, when the parent's reply (`--reply-to` the question) is `delivered` to C, then every `[blocked]` digest about C still queued is dropped before delivery and none is typed into the parent's Terminal afterwards; a `[blocked]` digest raised after the reply, for a new block, is delivered as before. Tests: `hb1_a_delivered_reply_drops_the_child_queued_blocked_digest`, `hb1_a_later_block_is_still_delivered` (`crates/messages/src/`).

**HB2 a continuation takes over the ended Agent's open Todos.** Given Agent A ended with open Todos it owns and the Daemon auto-spawned its continuation B (`Continues <name>`), when B starts, then each open Todo owned by A is owned by B, each through `todo.assign` with a Touch, and the `[ended]` Message does not say A ended with open Todos it owns; Todos owned by others and closed Todos are unchanged. Where no continuation starts, the `[ended]` Message is unchanged. Tests: `hb2_a_continuation_inherits_the_ended_agents_open_todos`, `hb2_without_a_continuation_the_ended_message_is_unchanged` (`crates/agents/tests/`), `hb2_a_handoff_leaves_no_ended_note_about_the_todos_it_handed_over` (`crates/rupd/tests/cc1_handoff.rs`).

**HB3 Agent refs are accepted positionally and `terminal read` has a cursor flag that exists.** Given `rup todo assign <todo> <agent>` with an Agent ref as `rup message send <to>` takes it, when it runs, then the Todo's owner is that Agent, as `--owner '{"kind":"agent","id":"<id>"}'` sets it; `--owner` also accepts a bare Agent ref beside the JSON Actor form, and an unknown ref exits 2 per I3 naming the ref. `rup terminal read <terminal> --from <n>` reads from that sequence as `--after <n>` does (X16), or exits 2 with stderr naming `--after`. `rup help todo assign` and `rup help terminal read` show the forms. Tests: `hb3_todo_assign_takes_a_positional_agent_ref`, `hb3_owner_flag_takes_a_bare_agent_ref`, `hb3_terminal_read_from_names_after` (`crates/rup/tests/cli.rs`).

**HB4 a delivery is typed apart from the user's own prompt.** Retired by AX11230d (`scenarios/door-feedback-queue.md`): a delivery is held until the user's prompt is submitted, so none is typed after a line break into it. Where no user text is unsent, the write is unchanged.

## Checks on origin/main

1. `crates/agents/src/handoff.rs`, `continues`, names the continuation; `crates/rupd/src/facts.rs` holds the `[ended]` text HB2 changes.
2. `crates/agents/src/claude_code/mod.rs`, `LEAD_IN`, holds the delivery prefix; `crates/agents/tests/scenarios/steer.rs` writes it.
3. `scenarios/todo-owner-errors.md`, **OW1**, holds the owner forms HB3 extends.
