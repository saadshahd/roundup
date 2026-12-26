# An Extension may answer the Daemon's typed questions; the Daemon decides and the rules stay the fallback (ED1–ED10)

Module: `crates/agents` (`src/claude_code/one_shot.rs`), `crates/rupd` (`src/extensions/`, `attention.rs`), `crates/contracts` (`src/extension.rs`), `extensions/jev`, `packages/contracts/generated/`. Ids: ED1–ED10. Principles: P9, P14 (`PRINCIPLES.md`); MC45, MC46 (`scenarios/machine-custom.md`); A7180b (`scenarios/stop-needs-you.md`); A39 (`scenarios/ask-bar.md`); EP3, EP5, EP21 (`scenarios/extension-panels.md`). Work order: [#10179](https://github.com/saadshahd/roundup/issues/10179). This file is specification only: every test named here ships with its implementing Issue.

Decided by the owner (2026-12-14):

- `decide` is an optional Extension capability. With no `decide` Extension, or with it off, roundup behaves exactly as it does today.
- The Daemon decides; the Extension only answers. It never sets a Kind, a Weight, an order or an alert.
- Out of scope: Weight (QD3), the waiting record's ask (`scenarios/why-waiting-record.md`) and the holder of an ask (OAP1) stay model-free. Revisit them after the stop judge's shadow log shows its hit rate.

## Checks on main

1. `crates/agents/src/claude_code/one_shot.rs`: today's typed `claude -p` calls on Haiku, which A7180b and A39 use.
2. `crates/rupd/src/attention.rs`, function `refusal`: MC45 and MC46 refuse an Extension's reach into attention; ED8 leaves it as it is.
3. `crates/rupd/src/github_token.rs`: reads the environment variable a setting names; the Daemon never stores the value (ED7 reads the provider key the same way).
4. `scenarios/extension-panels.md`, heading `EP5 a capability is granted only by the owner's attested approval`: `decide` is granted as `asks` is.
5. `scenarios/stop-needs-you.md`, heading `A7180b one model call reads what the rules cannot`, and `scenarios/ask-bar.md`, heading `A39 the Placement call`: ED5 and ED9 keep every clause.

## The capability and its seam

**ED1 `decide` is offered to every Extension and granted by the owner's approval.** Contract change (the Contract recipe). Given the capability `decide` in a manifest's `uses`, then `hello.offers` holds it for every Extension and `hello.granted` holds it only after the attested approval of EP5; adding `decide` to an approved manifest grants nothing until approved again. An Extension not granted it never receives a `decide` frame. Tests: `ed1_decide_is_granted_only_after_attested_approval`, `ed1_an_unapproved_extension_receives_no_decide_frame`.

**ED2 one provider seam serves every typed question.** Contract change (the Contract recipe). Given a typed decision point (the stop judge A7180b, ask placement A39, the start screen), then it asks one `Decider` seam in `crates/agents`, which routes to the built-in Haiku provider (`one_shot.rs`) unless a granted `decide` Extension is on for that point (ED3). A stop the provider is unsure of goes on to the built-in Haiku (ED11b, `scenarios/extension-really.md`). Today's typed `claude -p` calls all move behind the seam in the same PR, and no decision point calls `one_shot` directly. Tests: `ed2_every_typed_call_goes_through_the_decider`, `ed2_the_default_provider_is_built_in_haiku`.

**ED3 one toggle per decision point, off unless its manifest says otherwise, each with a shadow mode.** Given an Extension granted `decide`, then its settings hold one bool per decision point (`stopJudge`, `placement`, `startScreen`, `screenAsk` of PS13 in `scenarios/terminal-program-status.md`, and `permissionAdvice` of PVA1 in `scenarios/permission-advice.md`, which has a shadow mode only), each off unless its manifest declares it on by default (XM22), and each has a shadow mode: it asks the provider, writes one line to `decide.log` in the Daemon's state directory (its last 200 lines, as `stop-check.log` keeps them) holding the time, the point, the rules' verdict and the provider's answer, and changes nothing. A point that is off asks no provider and logs nothing; a point that is on logs only an unsure stop (ED11b). Turning a toggle on is the user's ask to spend usage (P9): no run turns one on. The Extension and each toggle can be turned off at any time, and the next question then uses the built-in provider. Tests: `ed3_every_toggle_is_off_by_default`, `ed3_shadow_mode_logs_and_changes_nothing`, `ed3_an_off_point_asks_no_provider`, `ed3_turning_the_extension_off_restores_the_built_in_provider`, `ed3_a_switch_flip_takes_effect_without_a_restart`.

## What a frame carries and what the Daemon does with it

**ED4 a `decide` frame carries state and typed questions; the answer carries probabilities and confidence.** Contract change (the Contract recipe). Given a decision point that needs the provider, then rupd writes `decide {id, point, state, questions}` on the Extension's stdin, `questions` being Choice, Score and yes/no questions, and the Extension answers `decided {id, answers}`, each answer typed to its question with its probabilities and a `confidence` between 0 and 1. A frame for a question id the Daemon did not ask, a second answer, an answer of the wrong type and an unknown field are ignored with one `extension.problem` (EP4). Tests: `ed4_a_decide_frame_carries_typed_questions`, `ed4_an_unasked_duplicate_or_mistyped_answer_is_ignored_once`.

**ED5 rules decide first; the provider is asked only what the rules cannot tell.** Given a stop the rules tell (A7180b's rules), or a placement the rules settle, then no provider is asked. Given one they cannot tell, then the provider is asked, and an answer with `confidence` of at least 0.8 or at most 0.2 on its yes/no question is acted on by the Daemon's own code; an answer between them keeps the rules' verdict, except that an unsure stop asks the built-in Haiku (ED11b). An error or no answer within the limit A7180b names (20 s) keeps it too. Every A7180b and A39 test passes unchanged with no `decide` Extension. Tests: `ed5_a_settled_case_asks_no_provider`, `ed5_a_confident_answer_is_acted_on_by_the_daemon`, `ed5_a_middle_band_answer_keeps_the_rules_verdict`, `ed5_an_error_or_a_timeout_keeps_the_rules_verdict`.

**ED6 an Extension that fails to answer fails open, with one `extension.problem`.** Given a `decide` Extension that exits, throws, times out or answers malformed, then the Daemon uses the rules' verdict for that question, raises one `extension.problem` (except a timeout, a provider error, a malformed model reply or a closed connection, which XM30 logs without one; an answer frame the Daemon rejects under ED4 is the Extension's own fault and keeps its one problem) naming the Extension and the cause, and asks again at the next question; the Agent, the Ask and every other Hook go on. Test: `ed6_a_failed_provider_raises_one_problem_and_the_rules_decide`.

## The provider and its limits

**ED7 `extensions/jev` is the first provider.** Given `extensions/jev` on `@typesafe-ai/sdk`, then its settings are the provider URL (the hosted API, or a local server that speaks the same `POST /v1/systemone` API), the name of the environment variable that holds the key (read as `github_token.rs` reads its variable: the Extension's settings and the Daemon's files never hold the value) and the toggles of ED3. With the variable unset the Extension answers each question with an error and ED6 holds. It shows no cost, price or token count (P14). Tests: `ed7_jev_reads_the_key_from_the_named_variable_only`, `ed7_jev_posts_to_the_configured_url`, `ed7_jev_with_no_key_answers_an_error`, `ed7_no_setting_or_log_line_holds_the_key`.

**ED8 the Extension only answers: it sets no Kind, Weight, order or alert.** Given any answer of any Extension granted `decide`, then the Daemon's own code reads it as a typed value and nothing else; a `decided` frame that carries a Kind, a Weight, an order or an alert field is ignored for it. MC45 and MC46 refusals still hold for every Extension, and the `refusal` check of `attention.rs` is unchanged. Tests: `ed8_an_answer_carries_no_kind_weight_order_or_alert`, `ed8_the_mc45_and_mc46_refusals_hold_for_a_decide_extension`.

**ED9 with no `decide` Extension, behaviour is as today.** Given no Extension, or one not granted `decide`, or one turned off, then every A7180b and A39 test passes unchanged, the built-in Haiku provider answers, and no `decide` frame, `decide.log` line or settings row exists. Tests: the A7180b and A39 tests unchanged, and `ed9_no_decide_extension_leaves_no_trace`.

**ED10 weight, the waiting record's ask and the holder of an ask stay model-free.** Given a `decide` Extension with every toggle on, then QD3's Weight, the waiting record's ask and OAP1's holder of an ask ask no provider. Policy beyond the test. Test: `ed10_no_other_point_asks_a_provider`.

Observer: `cargo nextest run -p agents -p rupd` with a fake provider and a paused clock; a real provider call is not run in a test (P9). `loop/rules.sh vocab` exits 0.
