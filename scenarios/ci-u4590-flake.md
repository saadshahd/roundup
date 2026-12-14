# U4590's first-fit guard stays green on main

Module: `apps/desktop/src/`

Scope: `apps/desktop/src/terminal/u3517_browser.test.ts`, the helpers it uses (`apps/desktop/src/ui/tabsBrowser.ts`, `apps/desktop/src/testing/`) and the terminal source its failure names. No `.github/workflows/` except `check.yml`, no `.agents/`. Source: #9994, `main` run 49168380062 (head c7156ff58), web job 11: `u4590_first_fit_keeps_later_output_visible` failed after one retry with an agent-browser `eval` command failure, and `publish` was skipped.

## Checks on main

1. Guard: `apps/desktop/src/terminal/u3517_browser.test.ts`, `u4590_first_fit_keeps_later_output_visible`, holds U4590's then-clause (`scenarios/ui-terminal-type.md`).
2. Rerun-green rule: `scenarios/ci-verdict.md`, heading CI7295m.
3. Test rules: `AGENTS.md`, rule 10.

## Acceptance

**CI9994a the failing `eval` is traced to its cause.** Given the log of run 49168380062 and the guard's source, when the failing `eval` is read against the app code it queries (`window.__fitter`, `.pane-screen`, `window.__terminals`), then the PR names the cause as a test-side race, a harness fault or a product defect in U4590's path, and a product defect gets a scoped Issue of its own (policy; observer: the PR body and the diff).

**CI9994b the guard passes 20 runs in a row.** Given `u4590_first_fit_keeps_later_output_visible`, when `pnpm --filter desktop exec vitest run src/terminal/u3517_browser.test.ts -t u4590_first_fit_keeps_later_output_visible` runs 20 times in a row as CI runs its lane, then every run passes without a retry, and the PR holds the count and the command (policy; observer: the PR body and its run output).

**CI9994c no weakening.** Given the PR, when its diff is read, then no test is skipped, weakened or deleted, no retry is added, no timeout widened, and the guard still fails when the first visible frame's cols and rows differ from FitAddon's or later output is not painted in the same mounted view (CI7295m) (policy; observer: the review of the diff).
