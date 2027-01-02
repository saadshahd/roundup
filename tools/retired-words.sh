#!/usr/bin/env bash
# B3563f/U5501: reject retired delivery words, except exact held-alert vocabulary and AI7152c's refusal text.
# Scan production roots, comments and tests included, in any case. `$1` is the root.
set -euo pipefail
root=${1:-.}
cd "$root"
roots=()
for dir in apps/desktop/src apps/desktop/src-tauri/src crates/*/src crates/contracts; do
    [ -d "$dir" ] && roots+=("$dir")
done
[ ${#roots[@]} -gt 0 ] || exit 0
# U5501 reuses the user label for alert snapshots only. Exact file/token pairs below
# permit that vocabulary without allowing retired delivery names or new call sites.
python3 - "${roots[@]}" <<'PYTHON'
import pathlib
import re
import sys

alert_tokens = {
    "crates/rupd/src/feedback_tests.rs": {
        "af13_held_calls_show_as_a_draft_after_rupd_starts",
        "af18_a_message_to_an_agent_never_held_and_other_failures_still_record",
        "af16_held_calls_make_one_draft_per_tool_named_for_the_tool",
        "af37_held_calls_with_different_causes_share_one_draft_and_list_each_cause",
    },
    "crates/rupd/src/feedback_reports_tests.rs": {
        "af29_a_held_call_carries_the_engine_and_model_of_its_agent",
        "af29_a_held_call_from_a_removed_agent_carries_neither",
    },
    "crates/rupd/src/extensions/tests/hu140_idle.rs": {"hu140_ended_is_never_held_back"},
    "crates/rup/src/mcp/tests.rs": {"held"},
    "crates/rup/src/cli/help.rs": {"held"},
    "apps/desktop/src/sharedCopy.ts": {"held"},
    "apps/desktop/src/rail/RailFooter.tsx": {"held", "held-content", "held-line", "held-row"},
    "apps/desktop/src/rail/RefusedLine.tsx": {"held-content", "held-line", "held-row"},
    "apps/desktop/src/rail/copy.ts": {"held", "held:"},
    "apps/desktop/src/rail/styles.css": {"held-content", "held-line", "held-row"},
    "apps/desktop/src/rail/u5501_capture.test.ts": {
        "-held-refused", "held-row", "u5501_rendered_levels_held_and_refusal",
    },
    "apps/desktop/src/rail/u5501_held.test.tsx": {
        "held", "held-row", "roundup:held:",
        "u5501_a_failed_open_preserves_held_rows_and_a_gone_target_drops_its_row",
        "u5501_held_rows_keep_event_identity_content_and_order_across_reopen",
        "u5501_opening_an_agent_clears_only_its_held_rows",
    },
    "apps/desktop/src/rail/u6249d_failure.test.tsx": {"held", "held-row"},
    "apps/desktop/src/ui/u6398a_surfaces.test.tsx": {"held"},
    "apps/desktop/src/boards/sb_notes.test.tsx": {
        "sb17_retry_after_no_reply_sends_nothing_while_the_first_send_is_pending",
        "sb17_a_note_written_while_a_send_is_held_goes_in_the_next_send",
    },
    "apps/desktop/src/toasts/u9681_busy.test.tsx": {
        "u9681a_a_leaving_card_shows_the_next_held_one",
        "u9681b_leaving_busy_shows_the_held_ones_one_at_a_time_and_none_is_lost",
    },
    "crates/messages/src/failure.rs": {"held"},
    "crates/messages/src/tests/dcl_tests.rs": {"u6260a_held_prompt_is_reported_to_its_sender"},
    "apps/desktop/src/ui/u6239_browser.test.ts": {
        "held", "u6239a_the_held_tab_is_under_the_pointer",
        "u6554a_held_tab_is_opaque_and_on_top", "u6554b_every_held_row_is_opaque_and_on_top_",
    },
    "apps/desktop/src/boards/sb21_board_esc.test.tsx": {"sb21_a_held_esc_never_closes_the_board"},
    "apps/desktop/src/boards/sb_agent.test.tsx": {"sb12_polish_sends_the_selection_and_marks_it_held"},
    "apps/desktop/src/toasts/watch.tsx": {"held"},
    "apps/desktop/src/toasts/u5501_levels.test.tsx": {"held"},
    "apps/desktop/src/toasts/u8668_writing.test.tsx": {"held", "u8668c_held_alerts_come_at_once_one_per_agent_for_the_current_state"},
    "apps/desktop/src/state/connectedProject.ts": {"createHeld", "held", "held:"},
    "apps/desktop/src/state/held.ts": {"createHeld", "heldSchema", "roundup:held", "roundup:held:"},
    "apps/desktop/src/terminal/screens.ts": {"held"},
    "crates/rupd/src/attention.rs": {"held"},
    "crates/agents/src/rail_view.rs": {"held", "PinCheckKind::Held"},
    "crates/agents/src/rail_view/tests.rs": {"pv11667b_readers_answer_while_runs_is_held"},
    "crates/agents/src/rail.rs": {"PinCheckKind::Held"},
    "crates/agents/src/pin_range.rs": {"held"},
    "crates/contracts/src/agent/launch.rs": {"held", "Held"},
    "crates/rup/src/mcp/agent_tools.rs": {"held"},
    "crates/rupd/src/config_tests.rs": {"held"},
    "apps/desktop/src/testing/shardDurations.json": {"u5501_held"},
    # AI7152c: the refusal text `name "x" is held by ...`, as `scenarios/app-identity.md` words it.
    "crates/contracts/src/identity.rs": {"held"},
    "crates/rupd/src/fork_tests.rs": {"held"},
    "crates/rupd/src/cb8787_tests.rs": {"HELD", "HELD:", "hm8660b_a_hot_read_answers_while_a_write_is_held"},
    # B56b: the deadline note carries `held: <n>m`, as `scenarios/messages.md` words it.
    "crates/messages/src/wake.rs": {"held:"},
    "crates/sim/src/isolate.rs": {"sim30_a_held_cpu_fails_the_probe_and_returns"},
    "apps/desktop/src/rail/tg15_send_now.test.tsx": {"tg15_send_now_sends_the_held_message_and_the_card_says_what_follows"},
    "apps/desktop/src/extensions/epr.test.tsx": {"epr4_a_refused_node_with_a_held_panel_is_dimmed_and_told_selected_false"},
}

bad = set()
for root in sys.argv[1:]:
    for path in pathlib.Path(root).rglob("*"):
        if not path.is_file() or {"node_modules", "target"}.intersection(path.parts):
            continue
        data = path.read_bytes()
        if b"\0" in data:
            continue
        source = data.decode("utf-8", errors="replace")
        allowed = alert_tokens.get(str(path), set())
        if re.search("takeover", source, re.IGNORECASE) or any(
            token not in allowed
            for token in re.findall(r"[\w:-]*held[\w:-]*", source, re.IGNORECASE)
        ):
            bad.add(str(path))
if bad:
    print("retired word (takeover, held) in:", *sorted(bad), sep="\n", file=sys.stderr)
    sys.exit(1)
PYTHON
