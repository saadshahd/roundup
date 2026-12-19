# A verdict is recorded beside each child permission prompt, and changes nothing (PVA1–PVA4)

Module: `crates/agents` (`src/permission_advice.rs`, `src/claude_code/decide.rs`), `crates/rupd` (`src/extensions/decide.rs`). Ids: PVA1–PVA4. Work orders: [#10760](https://github.com/saadshahd/roundup/issues/10760), [#10948](https://github.com/saadshahd/roundup/issues/10948). Principles served: P3, P4, P9, P14 (`PRINCIPLES.md`); ED1–ED9 (`scenarios/extension-decide.md`).

Source: most permission prompts on child Agents end in allow, yet each raises `needs-you` and its note can start a Door turn. The prototype is the read-only advisor hook of `@saadshahd/really` (`examples/advisor-hook.ts`, decisions `wardenWait` and `wardenOutside` in `lab/decisions.ts`). Its recordings (`really lab fit`) gave:

| Case set | Band | Brier vs base |
| --- | --- | --- |
| public permission cases | gate-outside fit@0.95, 0 wrong approvals held out | 0.298 vs 0.243 |
| public permission cases | gate-wait fit@1 | 0.225 vs 0.243 |
| recent real prompts | gate-wait fit@0.9 | 0.329 vs 0.246 |

On recent real prompts the model scores worse than always guessing the base rate, so this work approves, denies and holds nothing: shadow only. Adopting a band is a later Issue (PVA3).

## Checks on main

1. `crates/agents/src/claude_code/launch.rs`, `STATE_EVENTS`: `PermissionRequest`, `PostToolUse`, `PostToolUseFailure`, `Stop` and `UserPromptSubmit` already reach `rup signal`, so the advisor needs no hook of its own and a child's settings file is unchanged.
2. `scenarios/extension-decide.md`, heading `ED3`: one toggle per decision point, off by default, and `decide.log` as the shadow record.
3. `scenarios/hook-never-waits.md`: a hook never delays Claude Code.

**PVA1 a child's shown permission prompt asks the advisor, in shadow only.** Given a granted `decide` Extension (ED1) with `permissionAdviceShadow` on, when a child Agent's `PermissionRequest` hook arrives, then rupd asks the Extension one yes/no question (`allow`: would the user allow this call) at the `permissionAdvice` point, off every lock and within 20 s, with the tool, its input and the folder it runs in. The point has no "on" toggle: its answer never allows, denies or holds a prompt, and the hook's reply to Claude Code is the same as with the toggle off. A Door's prompt, an `AskUserQuestion` and an `ExitPlanMode` ask nothing. With the toggle off, or no Extension granted `decide`, no provider is asked and nothing is written (ED9). `PreToolUse` never asks: only a prompt Claude Code shows does. Tests: `pva1_an_off_point_asks_no_provider_and_logs_nothing`, `pva1_a_doors_prompt_gets_no_record`, `pva1_a_question_or_a_plan_opens_no_prompt`.

**PVA2 each answered prompt gets one record line.** Given a prompt PVA1 asked about, when a `PostToolUse` or `PostToolUseFailure` of the same tool and input arrives, then the answer is `allow`; when the turn ends first (`Stop`, `StopFailure`, `UserPromptSubmit` or `SessionEnd`), it is `deny`. Then one line joins `decide.log` (ED3, its last 200 lines): the time, `permissionAdvice`, the Agent id, the tool name, a 16-digit hash of the input (never the input text, which may hold a secret), the answer, and the advisor's verdict: `approve` or `hold` with yes and confidence at 0.8 or more, `unsure` below, `error: <cause>`, or `late` when no answer came before the prompt's. Nothing else reads the line: no Status, waiting record, `needs-you` note, Message or Door turn changes with it (P3, P9). Tests: `pva2_a_prompt_gets_one_verdict_line_and_its_answer_joins_it`, `pva2_the_turn_end_answers_an_open_prompt_deny`, `pva2_a_run_answers_only_its_own_prompt_and_the_turn_end_the_rest`, `pva2_the_verdict_word_follows_the_confidence`, `pva2_a_verdict_changes_no_status`.

**PVA4 identical prompts in one turn are answered newest first.** Given two open prompts of one Agent with the same tool and input hash, when a `PostToolUse` or `PostToolUseFailure` of that tool and input arrives, then it answers the newest of them `allow`, and each older one still open is answered `deny`: Claude Code shows one prompt at a time, so an older prompt was resolved without a run before the newer one appeared. Given a `PostToolUse` of a tool and input that match no open prompt (an auto-allowed call, which PVA1 never asked about), then nothing is recorded and no open prompt of another tool or input changes. Tests: `pva4_a_run_answers_the_newest_identical_prompt_and_the_older_ones_deny`, `pva4_a_run_with_no_open_prompt_records_nothing`.

**PVA3 a band is adopted only at zero wrong approvals held out.** Policy, no code: turning `permissionAdviceShadow` on is the owner's ask to spend usage (P9), and no run turns it on. After enough recorded prompts, a refit on the record uses `really lab fit`; a later Issue adopts a band only when it holds zero wrong approvals on held-out prompts and beats the base rate's Brier score on recorded real prompts. Until then the point stays shadow only. Observer: the refit's rates pasted on that Issue.

Observer: `cargo nextest run -p agents --test scenarios pva` and `cargo nextest run -p agents permission_advice` with a fake provider; no test calls a real provider (P9).
