# Main run 50707872356 goes green again

Module: `crates/messages`, `crates/rupd`, `crates/rup`, `apps/desktop/src`

Scope: `check` run 50707872356 on `main` (728f783bf) failed `rust 1`, `rust 3`, `rust 4`, `web 3` and `chromium`. Source: #11419. Every failure is a deterministic semantic conflict between merges that each passed `check` alone on a stale base; none is a runner resource limit. No failing test is skipped, weakened or deleted; where a scenario below refines an older one, the older scenario's test changes only as that clause names.

## Checks on origin/main

1. Delivery cut: `crates/messages/src/note_inbox.rs`, `deliver_typed` (`notes.truncate(1)` from AX11230d, `scenarios/door-feedback-queue.md`) against the plugin loop in the same function (OP2, OP3, OP5, `scenarios/typed-delivery-guard.md`).
2. Failed-call record: `crates/rupd/src/route/mod.rs`, `dispatch_parsed` (`input`, `record_failed_call`, from AF9, `scenarios/` feedback drafts) against `route::tests::r5638c_dispatch_consumes_large_write_without_payload_clones`, `concurrent_tests::d9_connection_state_changes_precede_later_requests`, `a8646b_drift_note.rs`, `crates/rup/tests/mcp/children.rs`.
3. Reports surface: `apps/desktop/src/reports/ReportsPane.tsx`, `apps/desktop/src/copy.test.ts` `u471_copy_modules_belong_to_their_surfaces`, `apps/desktop/scripts/budgets/startup.mjs` (entry 696594 gzip bytes against a 696572 ceiling).
4. Panel kind question: `crates/rupd/tests/hu29_hum_bundled.rs`, `hu95_a_real_daemon_draws_the_panel_and_one_answer_starts_the_kind`; earlier #11124.

## Acceptance

**RM11419a a plugin takes every queued Message alone, and what it leaves is typed one Message per idle.** Refines OP2, OP3 and AX11230d. Given three queued Messages to an Agent whose plugin is listening, when the Daemon delivers, then each goes to the plugin alone in queue order (OP2); given the plugin takes the first and answers the second as typed, or no plugin listens, then the Messages it did not take are typed one per idle, each its own turn with its own sender line (AX11230d), never joined in one write; an unacknowledged handover still waits `typed; waiting for the receiver to start its turn` with the rest `the receiver is busy` (OP5). The OP3 clause "in one write" is retired for this reason; no test is deleted. Tests: `op2_each_message_goes_to_the_plugin_alone_in_queue_order`, `op3_what_the_plugin_does_not_take_is_typed_one_per_idle` (renamed from `op3_what_the_plugin_does_not_take_is_typed_in_one_write`), `op5_an_unacked_handover_awaits_its_receipt_and_types_nothing`, `ax11230d_two_deliveries_at_one_idle_are_separate_turns` (`crates/messages/src/note_inbox_op_tests.rs`, `crates/agents/tests/scenarios/steer.rs`).

**RM11419b a successful call copies no payload for the failed-call record.** Refines AF9 and R5638c. Given an Agent's call that succeeds with a 1 MiB write, when it is dispatched, then it allocates under 2,000,000 bytes, as R5638c asserts; a call that fails still becomes a Feedback draft holding its input (AF9). Tests: `r5638c_dispatch_consumes_large_write_without_payload_clones` (`crates/rupd/src/route/mod.rs`), `af9_a_failed_call_adds_a_call_to_a_draft_with_no_agent_action` (`crates/rupd/src/feedback_tests.rs`).

**RM11419c the Daemon's own events do not break a connection's ordering.** Refines D9 and AF9. Given a connection subscribed to events whose first call fails, when its identity changes and later requests run, then every event attributed to the connection's current identity carries that identity, and the `feedback.drafted` event the Daemon emits for the failed call carries actor `rupd` and is not counted as a stale identity. Test: `d9_connection_state_changes_precede_later_requests` (`crates/rupd/src/concurrent_tests.rs`), asserting the ordering of every non-Daemon event unchanged and the Daemon's one `feedback.drafted` event present.

**RM11419d a failed call leaves every Agent row but its Feedback count as it was.** Refines AF9, A8646B and U5531A. Given a rejected note over 2048 bytes or a refused `agent.setVisibility`, when the call fails, then no note, visibility or order changes, the caller's row `feedback_drafts` rises by exactly one, and every other field of every row is equal to its value before. Tests: `a8646b_a_note_over_2048_bytes_fails_and_records_nothing` (`crates/rupd/tests/a8646b_drift_note.rs`), `u5531a_visibility_authority_is_enforced_by_the_daemon` and `u5531a_spawn_visibility_is_atomic_and_defaults_shown` (`crates/rup/tests/mcp/children.rs`), each comparing rows with `feedback_drafts` aside and asserting its change.

**RM11419e the Reports surface keeps its copy and its startup budget.** Refines U471 and R3800. Given the Reports pane, when `copy.test.ts` and `check:startup` run, then `reports/ReportsPane.tsx` imports only its own surface's catalogue (or a shared one by type), and the startup entry is within its gzip ceiling without raising the ceiling. Tests: `u471_copy_modules_belong_to_their_surfaces` (`apps/desktop/src/copy.test.ts`), `pnpm --filter desktop check:startup`.

**RM11419f the panel's kind question shows on a real Daemon every time.** Refines HU95. Given the hum Agent's panel on a real Daemon, when one answer starts the kind, then `wait-<id>-chip` has kind `chip` in `panel.read` before the test's deadline, on the first attempt and without a retry or longer wait; the cause of the missing chip on `main` is named in the PR. Test: `hu95_a_real_daemon_draws_the_panel_and_one_answer_starts_the_kind` (`crates/rupd/tests/hu29_hum_bundled.rs`).

## Regression (policy)

No test is skipped, weakened or deleted, and no retry is added or timeout widened. The implementation PR's body names, for each of RM11419a to RM11419f, the merge that caused it.
