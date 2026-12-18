# A verdict is recorded beside each child permission prompt, and changes nothing (PVA1–PVA3)

Module: `crates/agents` (`claude_code/launch.rs`, the `--settings` file of A4), `crates/rup` (the hook command). Ids: PVA1–PVA3. Work order: [#10760](https://github.com/saadshahd/roundup/issues/10760). Principles served: P3, P4, P9 (`PRINCIPLES.md`).

Source: 85% of permission prompts on child Agents end in allow, yet each raises `needs-you` and its note can start a Door turn. The prototype is the read-only advisor hook of `@saadshahd/really` (`examples/advisor-hook.ts`, decisions `wardenWait` and `wardenOutside` in `lab/decisions.ts`); its recordings (`really lab fit`) gave:

| Case set | Band | Brier vs base |
| --- | --- | --- |
| public permission cases | gate-outside fit@0.95, 0 wrong approvals held out | 0.298 vs 0.243 |
| public permission cases | gate-wait fit@1 | 0.225 vs 0.243 |
| recent real prompts | gate-wait fit@0.9 | 0.329 vs 0.246 |

On recent real prompts the model scores worse than always guessing the base rate, so this work approves, denies and holds nothing: record mode only. Adopting a band is a later Issue (PVA3).

## Checks on main

1. `scenarios/agents.md`, heading `A4 spawn`: the per-Agent `--settings` file and its hook command.
2. `scenarios/agents.md`, heading `A3507b the `--settings` file holds only roundup's own keys`.
3. `scenarios/hook-never-waits.md`: a hook never delays Claude Code.
4. `crates/agents/src/claude_code/launch.rs`, `STATE_EVENTS`: `PermissionRequest` already reaches `rup signal`.

**PVA1 a child's settings file registers the advisor hook in record mode.** Given a child Agent's launch, then its `<n>.settings.json` holds one `PermissionRequest` hook that runs the advisor in record mode, beside A4's hooks and not instead of them. The hook's output is empty and its exit code is 0 in every case, so Claude Code receives no `allow`, `deny` or `ask` decision from it and shows the prompt exactly as without it (P3). A hook that fails, times out or finds no model leaves the prompt unchanged and records nothing. Policy: the hook is read-only (it writes only PVA2's record), never delays the prompt past `scenarios/hook-never-waits.md`, and a Door's own settings are unchanged. Tests (`crates/agents/tests/launch.rs`): `pva1_a_child_settings_file_holds_the_advisor_hook_in_record_mode`, `pva1_the_advisor_hook_answers_no_decision_and_exits_zero`, `pva1_a_failing_advisor_leaves_the_prompt_unchanged`.

**PVA2 each prompt gets one verdict record.** Given a child's permission prompt, when the advisor runs, then one line is appended to the Agent's own record beside its prompt, holding the Agent id, the prompt's tool name and a hash of its input (never the input text, since it may hold a secret), the advisor's verdict (`approve`, `hold` or `unsure`) and its confidence, and, once the prompt is answered, the user's or Door's answer (`allow` or `deny`). A prompt answered with no verdict records the answer alone. Nothing else reads the record: no Status, `needs-you` note, Message, `rail.tree` row or Door turn changes with it (P9). Tests (`crates/agents/tests/`): `pva2_a_prompt_gets_one_verdict_line_and_its_answer_joins_it`, `pva2_the_record_holds_a_hash_and_no_input_text`, `pva2_a_verdict_changes_no_status_note_or_message`.

**PVA3 a band is adopted only at zero wrong approvals held out.** Policy, no code: after enough recorded prompts (named on the Issue when the count is met), a refit on the record uses `really lab fit`; a later Issue adopts a band only when it holds zero wrong approvals on held-out prompts and beats the base rate's Brier score on the recorded real prompts. Until then PVA1's mode stays record. Observer: the refit's output pasted on that Issue.
