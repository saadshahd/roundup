# Perf: the page-start verdict holds against the runner's own noise (R12328a to R12328d)

Acceptance for #12328; module: `apps/desktop`. Journey stage: Enter. R8935d's test fails a change that slows a first open, and neither fails on the runner's own spread nor runs its lane past its time budget. This adds no contract, App seam command or Token; the 10% limit and the same-job pair of R8935d are unchanged.

## Checks on main

1. The verdict: `apps/desktop/src/perf/startMeasure.ts`, `judgeStart` and `SLOWER`; the run: `apps/desktop/src/perf/startRun.ts` and `apps/desktop/src/perf/r8935d_start_browser.test.ts`, `r8935d_the_first_rail_row_and_first_opens_stay_within_10_percent_of_the_merge_base_in_one_chromium_job`.
2. The acceptance it refines: `scenarios/perf-app-start.md`, R8935d.
3. The budget and the readings: `docs/perf.md`, the heading holding the "Measured on CI" paragraph.

**R12328a the spread of one commit against itself is recorded.** Given the `check` web lane's one Chromium job, when the same commit is built as both the head and the merge-base and measured as R8935d does (40 interleaved page starts each), then on several runs `docs/perf.md` records, per stage (first Rail row, Pad, Todo, Changes), the lowest and highest head-to-base ratio of the reading R8935d judges, with the runs' URLs and date. Policy: a recording, asserted by review reading the table against the runs' reports, never by a jsdom clock; the 10% limit is not raised to fit it.

**R12328b an over-limit stage is confirmed with fresh starts before it fails.** Given a stage whose reading is more than 1.1 times the merge-base's, when `judgeStart` is given the first pair and the spread of R12328a, then it returns the stage as unconfirmed and fails only when its fresh starts (head and merge-base interleaved, in the same job) also exceed 1.1 times; a stage within the limit on the first pair is never measured again. Planned test `r12328b_an_over_limit_stage_fails_only_when_fresh_starts_confirm_it` in `apps/desktop/src/perf/`, with the R12328a spread as input and no browser: the same commit on both sides passes at the highest recorded ratio; a stage slowed by more than 10% fails on the first pair and on its repeat; a stage over on the first pair and within on the repeat passes and keeps its diagnostic line; an unmeasured stage is still exit 2 (R7).

**R12328c the repeat stays inside the lane's budget.** Given a run in which one stage is over the limit, when the test repeats it, then it opens only that stage's surface, builds neither side again, and the test's time on CI is no more than its time before the change plus the repeated stage's starts, under the lane's 720 s budget. Policy: asserted by the PR showing the test's time on CI before and after, and by `startRun.ts` calling no build on the repeat, read by review; never by a jsdom clock.

**R12328d a run where all four stages repeat still gives a verdict.** Given all four stages over the limit on the first pair, when the test repeats them, then it measures them together in one pass of 20 interleaved page starts a side, ends inside the test's 480 s, and `target/start-measure.json` records how long the builds, the first measure and the repeat took. Planned test `r12328d_every_over_limit_stage_repeats_in_one_pass_of_20_starts_a_side` in `apps/desktop/src/perf/`, with a measure stand-in that records the passes and their starts. Policy: the time on CI is asserted by the PR showing a run with all four repeats forced, read by review.

Policy: the report `target/start-measure.json` names each repeated stage and both readings, so a pass after a repeat is visible. Not in scope: the 16 ms and 300 ms targets (R9119a to R9119c, `docs/perf.md`). Validation: `loop/rules.sh vocab` and `loop/rules.sh scenario-ids` exit 0.
