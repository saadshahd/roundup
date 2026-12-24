# A failed side call leaves a quiet, useful log (SN1 to SN4)

Module: `crates/agents`. Ids: SN1, SN2, SN3, SN4. Acceptance for [#8887](https://github.com/saadshahd/roundup/issues/8887), key `issue-noise-side-call-logs`. Terms: Agent, Daemon (`GLOSSARY.md`). Extends A7180b (`scenarios/stop-needs-you.md`). Source: the owner's Project logs on a Mac, 2026-12-07: 567 lines of `links.log` and `stop-check.log` ended in `exit: exit status 1` with no cause, 44 in `timed out after N seconds`, 8 in `no answer in 20 seconds`, in bursts (four lines in 15 s for one Agent). The links call and `links.log` are retired by LKS6 ([#12380](https://github.com/saadshahd/roundup/issues/12380)): SN1 to SN4 hold for the stop check alone. No change to what an Agent's stop state shows (A7180b); no turn or message text in a line (A7180b); no contract, RPC method or Token.

Policy, Must not: the stop check itself, its limit and its result are unchanged; its log keeps its last 200 lines.

**SN1 a failed side call retries once before it is logged.** Given a stop-check call (A7180b) that fails, when it fails the first time, then the same call runs once more with no line written; a second failure writes one line as A7180b says; a retry that answers is treated as the call's answer, with no line. The retry runs after the stop and holds no lock. Asserted in `sn1_a_failed_call_retries_once_and_logs_only_the_second_failure` and `sn1_a_retry_that_answers_writes_no_line` in `crates/agents/src/stop_judge.rs` tests (a fake model that fails once, then twice).

**SN2 identical consecutive causes for one Agent are one line with a count.** Given an Agent whose failures, logged by `log_stop_failure`, hold the same cause as that Agent's last line in that log, when the cause repeats, then the last line is rewritten with the count `x<n>` (the second is `x2`) and its time is the latest; no new line is added. A different cause, or another Agent's failure in between, starts a new line. Asserted in `sn2_the_same_cause_five_times_is_one_line_x5` in `crates/agents/src/stop_judge.rs` tests (`log_stop_failure`), feeding the same cause 5 times and asserting one line holding `x5`, and one test that another cause or Agent in between starts a new line.

**SN3 a logged line names a cause.** Given a failure whose cause is empty or only `exit: exit status 1` with no child stderr line, when it reaches `log_stop_failure`, then no line is written for it as given: the line names the first stderr line of the child (`one_shot` carries it), and a cause with none is logged as `no cause: the call exited without output` and never as an exit status alone. An empty cause is refused: it writes no line and counts as no failure. Asserted in `sn3_an_empty_cause_is_refused` and `sn3_an_exit_status_alone_is_never_the_line` in `crates/agents/src/stop_judge.rs` tests.

**SN4 the line holds no turn or message text.** Given any failure of SN1 to SN3, when its line is written, then it holds none of the turn text or message, as A7180b requires; the Agent's stop state is as it was. Asserted by the stop check's tests in `crates/agents/src/stop_judge.rs` (no new test).

## Checks on main

1. `scenarios/stop-needs-you.md`, A7180b: the stop check's log holds time, Agent id and name, cause, within a 200-line cap.
2. `scenarios/stop-needs-you.md`, heading **A7180b one model call reads what the rules cannot**: a failed call leaves the Agent `idle`.
