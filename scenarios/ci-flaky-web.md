# Web tests that turn main red

Module: `apps/desktop/src/`

Scope: the five test files below and the fixtures and helpers they use under `apps/desktop/src/`; the browser test setup if a cause sits there. No `.github/workflows/` except `check.yml`, no `.agents/`. Source: #8180, where 49% of PR `check` first attempts were red (200 of 410; web 156) and `web 1` turned `main` red in 10 of 17 web failures, from 23 red `main` runs of 2026-11-25 to 2026-11-28.

## Checks on main

1. Rerun-green rule: `scenarios/ci-verdict.md`, heading CI7295m (no test is cut, skipped or weakened to save time).
2. Heavy lane and shard files: `apps/desktop/src/testing/shardSequencer.ts`, `TimedSequencer`; `apps/desktop/vite.config.ts`, `defineConfig` test projects.
3. Test rules: `AGENTS.md`, rule 10.

## Acceptance

**CI8180a each failing test is fixed at its cause.** Given `u7610b_a_ten_thousand_line_rewrite_keeps_the_page_responsive` (`src/changes/u7610b_responsive_webkit.test.ts`, failing `expected 205 to 278 to be less than 200`), the three `u7672d_*` tests of `src/changes/u7672c_switch.test.tsx` (`this._parentWindow.matchMedia is not a function` at `src/rail/railFixture.tsx`), `u7685e_scanning_partial_failed_and_not_asked_each_say_so_and_done_with_none_says_nothing` (`src/changes/u7685_repeats.test.tsx`, `expected <p></p> to be null`), `u4692_modal_layers_block_the_direct_jump: recording` (`src/keys/u4692_attention.test.tsx`, timed out) and `u6550d_escape_after_a_pointer_lift_slides_each_row_once` (`src/rail/u6550d_browser.test.ts`, `payments: expected +0 to be 1`), when the PR is built, then it names each test's cause (a runner-load timing threshold, a missing `matchMedia` in the fake emulator, a race) and removes it; a cause that `main` already fixed is shown by the passing run of CI8180b, not assumed (policy; observer: the diff and the PR body).

**CI8180b each fixed test passes 20 runs in a row.** Given a test of CI8180a, when `pnpm --filter desktop exec vitest run <file>` runs 20 times in a row as CI runs its lane (four vCPUs, the other files of its shard beside it), then every run passes, and the PR holds the count and the command (policy; observer: the PR body and its run output).

**CI8180c u7610b keeps what U7610b names.** Given `u7610b_a_ten_thousand_line_rewrite_keeps_the_page_responsive`, when its threshold moves to a measure the runner's load cannot swing, or the test moves to a lane that does not gate `main`, then U7610b's then-clause (`scenarios/ui-changes-counts.md`) still holds, the test still fails when the page blocks, and the PR says which was done (policy; observer: the diff and U7610b's test).

**CI8180d no weakening.** Given the PR, when its diff is read, then no test is skipped, weakened or deleted, no retry is added, no timeout widened and no threshold raised (CI7295m) (policy; observer: the review of the diff).

## Runner load and u7610b (#10365)

Source: #10365, where PR #10291 (terminal files only) failed `u7610b_a_ten_thousand_line_rewrite_keeps_the_page_responsive` in `web 1` on attempts 1 to 4 with WebKit at 214 and 221 ms, while the same test passed on `main` and on that head on a Mac; #7929 and CI8180c name the same swing. Module: `apps/desktop/src/changes/`. No `.github/workflows/` except `check.yml`, no `.agents/`. Pattern held on `main`: `apps/desktop/src/perf/r8935d_start_browser.test.ts`, `baseCommit` and the test `r8935d_the_first_rail_row_and_first_opens_stay_within_10_percent_of_the_merge_base_in_one_chromium_job`.

**CI10365a u7610b measures the merge-base beside the head.** Given `u7610b_a_ten_thousand_line_rewrite_keeps_the_page_responsive` in one job, when it runs in Chromium and in WebKit, then it serves the merge-base's `apps/desktop` (as `r8935d` does, `BASE` else the merge-base of `origin/main` and `HEAD`) and the head's, runs the ten runs of the same seed and engine on both in turn so both see one runner's load, and reports each side's longest main-thread task (asserted in `u7610b_a_ten_thousand_line_rewrite_keeps_the_page_responsive`).

**CI10365b the limit fails a regression, not the runner.** Given CI10365a's two readings, when the head's longest task is 200 ms or more and the base's, measured in the same job, is under 200 ms or the head's is over 110% of the base's, then the test fails; when the head is 200 ms or more and within 110% of a base that is itself 200 ms or more, then it passes, since the runner and not the change blocked the page (asserted in `u7610b_the_verdict_fails_a_head_slower_than_its_base_and_forgives_a_loaded_runner`, a test of the verdict function alone). A head under 200 ms always passes.

**CI10365c U7610b still holds and nothing is weakened.** Given the edited test, when its diff is read, then the 200 ms limit, the `?dense` seed, the ten runs and both engines stay, no retry, skip or timeout is added, and a page that blocks 200 ms or more fails whenever its base does not; U7610b's "Responsive" and U7610d's "Margin" read as CI10365b amends them (policy; observer: the diff and the test; the PR says that the measure moved to base-versus-head, as CI8180c allows).

**CI10365d the lane stays as it is.** Given the change, then the test remains in the heavy lane and `web 1` shard rules of CI8180's checks 2 stay; no shard assignment changes (policy; observer: the diff).
