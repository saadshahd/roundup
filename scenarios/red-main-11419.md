# Red main after the one-Message delivery and failed-call recording

Module: `crates/messages/`

Scope: `crates/messages/src/note_inbox*`, `crates/rupd/src/route/`, `crates/rupd/src/concurrent_tests.rs`, `crates/rup/tests/mcp/children.rs`, `crates/rupd/tests/` (`a8646b_drift_note.rs`, `hu29_hum_bundled.rs`), `apps/desktop/src/copy.test.ts` and the startup entry of `apps/desktop/`, and the nine tests of #11419. No `.github/workflows/` except `check.yml`, no `.agents/`. Source: #11419, where `check` run 50707872356 failed `rust 1`, `rust 3`, `rust 4`, `web 3` and `chromium` at once. Two PRs that passed alone on a stale base merged together: AX11230d (#11309, one Message per idle) with OpenCode OP2/OP3/OP5 (#11368), and AF9 (#11315, failed Agent calls recorded) with the tests of `r5638c`, `d9`, `a8646b`, `u5531a`, U471 and the startup ceiling.

## Checks on main

1. One delivery per idle: `scenarios/door-feedback-queue.md`, AX11230d; `scenarios/typed-delivery-guard.md`, OP2, OP3, OP5.
2. Failed calls: `scenarios/agent-feedback.md`, AF9.
3. Payload bound: R5638c (`route::tests::r5638c_dispatch_consumes_large_write_without_payload_clones`).
4. Startup ceiling: `scenarios/perf.md`, R11143.
5. Copy modules: `apps/desktop/src/copy.test.ts`, `u471_copy_modules_belong_to_their_surfaces`.

## Acceptance

**RM11419a the plugin takes one Message per idle.** Given AX11230d, when a typed delivery or the OpenCode plugin loop takes Messages at one idle, then it takes the first only and the rest wait `the receiver is busy`; OP3's "typed in one write" is retired in favour of one Message per idle, and `op2_each_message_goes_to_the_plugin_alone_in_queue_order`, `op3_what_the_plugin_does_not_take_is_typed_in_one_write` and `op5_an_unacked_handover_awaits_its_receipt_and_types_nothing` expect one handover and one typed Message per idle, then the next on the next idle, in queue order (asserted in those three tests, each keeping its acknowledgement and receipt assertions; the last is renamed to its scenario if its name no longer says what it proves).

**RM11419b a failed call copies no payload.** Given AF9 recording every failed Agent call, when `route` dispatches a large write, then the payload is consumed once and recorded at most 16 KiB (R5638c), with no clone on a call that did not fail (asserted in `r5638c_dispatch_consumes_large_write_without_payload_clones`).

**RM11419c the Daemon's event order and note bound hold.** Given AF9's `feedback.drafted` event emitted by `rupd`, when connection state changes are followed by later requests, then the changes still precede them (asserted in `d9_connection_state_changes_precede_later_requests`), and a note over 2048 bytes still fails and records nothing, `feedback_drafts` on the Rail row unchanged by it (asserted in `a8646b_a_note_over_2048_bytes_fails_and_records_nothing`).

**RM11419d the Rail row reports drafts only when there are drafts.** Given `feedback_drafts` on the Rail row, when a child is spawned with visibility set or defaulted, or a caller without authority sets it, then the row carries the field only as AF9 defines and the child's visibility is atomic with its spawn (asserted in `u5531a_visibility_authority_is_enforced_by_the_daemon` and `u5531a_spawn_visibility_is_atomic_and_defaults_shown`, each keeping its assertions).

**RM11419e the web gates hold.** Given AF9's Reports pane, when `u471_copy_modules_belong_to_their_surfaces` and the startup size check run, then the pane's copy sits in its surface's module and the startup entry is within its ceiling without a raised ceiling, the pane loading lazily if it must (asserted in that test and the `chromium` startup check; R11143 stays as it is).

**RM11419f the panel's wait chip shows.** Given `hu95_a_real_daemon_draws_the_panel_and_one_answer_starts_the_kind`, which misses the panel's `wait-<id>-chip` (again after #11124), when a real Daemon draws the panel and one answer starts the kind, then the chip is drawn; the PR names the cause it found and fixes it there (asserted in that test, run 5 times in a row, with the command in the PR body).

**RM11419g nothing is weakened.** Given the PR, when its diff is read, then none of the nine tests of #11419 is skipped, deleted, retried or given a wider bound, and no ceiling is raised (policy; observer: the diff).
