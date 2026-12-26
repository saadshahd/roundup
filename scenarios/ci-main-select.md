# Selected push runs and a nightly full run

Module: `.github/workflows/check.yml`, `.github/actions/setup/action.yml`, `loop/affected.py`

Scope: a push to `main` runs `check` on what the merge reached, and a nightly run of `check` on `main` runs everything. Source: #8179, where post-merge `main` runs cost 29% of `check`-family job-minutes. The `plan`, `daemon`, `cache`, `cache-sweep`, `bundle-build` and `bundle` jobs run on every push as today; PR runs change in no way. `watch.yml`, `build.yml`, `qa.yml` and `.agents/` stay as `main` has them (L118).

## Checks on main

1. Selection: `.github/workflows/check.yml`, `jobs.plan` (`BASE`, `fetch-depth`, the `loop/affected.py` call) and the `rust`, `web` and `chromium` lane `if` lines.
2. Gate: `.github/workflows/check.yml`, `jobs.lanes` (the `jq -e` predicate) and `jobs.check`; `scenarios/ci-dispatch.md`, CI5915a to CI5915c.
3. Caches: `.github/actions/setup/action.yml`, `save-if`, `save-vendored` and `save-node`; `scenarios/ci-verdict.md`, CI7295b.
4. Red `main` handling: `.github/workflows/watch.yml`, the step "Rerun a red main once, then file it", which reads `gh run list --workflow check.yml --branch main --event push --limit 1`.
5. Release: `tools/release/promote.py`, which reads the artifact `stable-0.1.0-dev.<run_number>`.

## Acceptance

**CI8179a a push run's base is the newest green main commit.** Given a push to `main`, when `plan` sets `BASE`, then it is the newest `main` commit whose `check` run ended `success` (read from past runs of `check.yml`, `actions: read` on `plan`), never `HEAD^1`; a red run leaves the base where it was, so the next push re-tests the red diff; when no such commit is found or any read fails, `BASE` is empty, every lane runs, and `check`'s summary says the run tested everything and why (test: `test_ci8179a_` cases of `.github/workflows/check.test.mjs` running `plan`'s base step against a stub `gh` for a green history, a red-then-green history, a history with no green run and a failing read).

**CI8179b a replaced merge is still tested.** Given merge A's push run replaced while waiting by merge B's (`concurrency` group `check-push-main`), when B's `plan` runs, then B's base is the newest green commit before A, so B's selection covers A's diff (test: `test_ci8179b_` case of `.github/workflows/check.test.mjs`, a stub history in which A has no run and the base precedes A, asserting `loop/affected.py` run with that base selects a file only A changed).

**CI8179c a push run selects its lanes like a PR.** Given a push to `main` with a base from CI8179a, when `plan` runs, then `rust`, `web`, `ping` and the shard count come from `loop/affected.py` with that base, and `plan` and the lanes fetch enough history to reach it; a merge touching only docs skips `rust` and `web`, and `check` is green (test: `test_ci8179c_` cases of `.github/workflows/check.test.mjs` running `plan`'s selection on a fixture repository with a docs-only and a Rust-touching merge, and `jobs.lanes` and `jobs.check` on the docs-only result map).

**CI8179d planned skips pass on a selected push and on the nightly.** Given a push or `schedule` run whose lane results hold `skipped` for lanes that `plan` did not select, when `lanes` runs its predicate, then it exits 0; a skipped `plan`, and any `failure` or `cancelled` lane, exit 1; `bundle-build` and `bundle` skip on the nightly without failing it (test: `test_ci8179d_` cases of `.github/workflows/check.test.mjs` executing the aggregate step with the `push`, `schedule`, `pull_request` and `workflow_dispatch` result-map rows of CI5915a to CI5915c).

**CI8179e the nightly runs everything and publishes nothing.** Given `check.yml`'s `schedule` trigger (once a day, on `main`), when it fires, then `BASE` is empty and every lane runs, `daemon`, `cache` and `cache-sweep` run as on a push, and `bundle-build`, `bundle`, `publish` and the Dev and Stable feeds do not; `just promote` answers exit 3 for a nightly's `run_number`, as for any number never pushed (test: `test_ci8179e_` cases of `.github/workflows/check.test.mjs` reading `on`, `jobs.plan` and each job's `if` for the `schedule` event).

**CI8179f a red nightly files the red-main Issue once.** Given a `schedule` run whose lanes failed, when a last job of `check.yml` runs, then it reruns the failed jobs once and, if the rerun is red, files the Issue the watcher files for a red push, titled `Red main: check <sha>` with Key `red-main-check-<sha>`, and files none when an open Issue with that Key exists; a green rerun and a green nightly file nothing (test: `test_ci8179f_` cases of `.github/workflows/check.test.mjs` running the job's script against a stub `gh` for a green, a red-then-green and a red-twice nightly, and one with the Issue already open, counting `gh issue create` calls; observer: if `watch.yml` is needed, the build run says so in its `ask`).

**CI8179g PR lanes keep their caches.** Given a selected push run that skips lanes, when the nightly runs, then it saves the caches of the lanes a selected push skips (`save-if`, `save-vendored`, `save-node` hold for `push` on `main` and for the nightly), so a PR lane's setup stays within CI7295b's 90 s (test: `test_ci8179g_` case of `.github/actions/setup/cache.test.mjs` reading the three inputs for the `schedule` event; policy observer: the first nightly's PR setup times recorded in the PR or on #8179).

## Regression (policy)

No test is skipped, weakened or deleted, and no retry is added or timeout widened (CI7295m). The local promote watcher outside the repository reads the newest finished `main` push check; a green selected run proves less than before and the nightly's green is the full proof, which the implementation PR's body names for the user. The nightly's end starts one extra `build.yml` pick, which is harmless.
