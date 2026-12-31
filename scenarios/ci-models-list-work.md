# models.list is judged by work, not by time

Module: `crates/perf` (tests only; no Daemon behaviour changes). Terms: Project, Daemon (`GLOSSARY.md`). Ids: CI12450a–CI12450d. Work order: #12450. Replaces the clock check of R5355 and CI10555b (`scenarios/perf-large-project.md`, `scenarios/ci-timing-flakes.md`) for `models.list`.

Scope: `crates/perf/tests/large_project.rs` and the helpers it uses. No `.github/workflows/`, no `.agents/`, no `limit` in `crates/perf/large-project-budgets.json` rises (policy; review rejects a higher `limit`).

**CI12450a models.list does the same work on any Project.** Given a `rupd` serving a small Project and a `rupd` serving the large Project of R5220, when `models.list` is called 20 times on each after one warm-up call, then the work the Daemon does for those calls is equal within a fixed tolerance: the files it opened or bytes it read (the `rchar` and `syscr` fields of `/proc/<pid>/io`) and the programs it started (child processes counted before and after) differ by no more than the tolerance, and `models.list` reads and starts the same on both (`r12450a_models_list_work_is_the_same_on_a_small_and_a_large_project`). No assertion reads a clock.

**CI12450b a walk of the Project fails the test.** Given the test of CI12450a and a `models.list` changed to walk the Project (a directory listing or a file read per Agent), when the test runs, then it fails and names the count that differed with both values, and the PR shows that failure once from a throwaway change it does not keep (`r12450b_a_models_list_that_walks_the_project_fails_the_work_count`; proof: the PR body names the run and its output, policy).

**CI12450c no single clock reading fails a pull request.** Given `r5355_models_list_cost_is_not_the_project`, when the PR merges, then the test is replaced by the test of CI12450a, and any clock check on `models.list` that remains fails only when a second reading confirms it through `confirmed_over`, as the `r5220` tests do (`r5355_one_slow_interval_does_not_fail_the_gate` and `r5355_a_regression_fails_in_both_samples` stay unchanged).

**CI12450d a settled Daemon is idle.** Given a `rupd` serving the large Project of R5220 after one `models.list` call, when the test's `settle` has returned, then the Daemon reads no more than the tolerance of CI12450a over the next 8 s, because `settle` first waits for the Daemon's first Mac load reading, whose `mac.loadChanged` Event is the first write to `project.db` and reads its pages cold (`r12450a_a_settled_daemon_on_a_large_project_reads_nothing_while_idle`).
