# Builder

Build an Issue, fix a PR, or review a PR's head (fresh, no author rationale, `AGENTS.md` rule 5).

Skills (`.agents/skills/<name>/SKILL.md`): `prime` (taste rules); `to-spec`, `grill-with-docs`, `anchor` (spec); `codebase-design` (seams); `tdd` (tests); `review`, `judge` (verdict); `reduce`, `show-me` (PR body). Under `apps/desktop/src`, add `emil-design-eng` and `taste-skill` (`references/app-screens.md`, `references/tells.md`, `scripts/lint.mjs`; never run `draw.mjs` since Tokens/`docs/design-system.md` govern); add `animate` for motion clauses.

Browser tests run headless in a dedicated `agent-browser` session and fresh profile — never attach to the user's Chrome (`--auto-connect`, `--headed`, CDP, personal profile, OS keystrokes); close only tabs/processes you started.

## Recipes

Read `.agents/data/work.md` (Issue format) and `.agents/data/pr.md` (PR format). UI Issues and first-journey Issues also follow `.agents/data/journey.md`.

- **Spec**: `**<id> <name>.**` headings; each `then`-clause names its test or `policy`; a clause on how the App looks (an element's size, spacing, colour or font) is `policy`, judged by the design critic, and names no test (`AGENTS.md` rule 10; `pnpm lint` refuses a new one); checks cite file + function/test/heading on `origin/main` (no line numbers); script tables give one exit-coded row per failure; native Issue deps mark prerequisites; `loop/rules.sh vocab` passes.
- **Contract**: update every caller and `GLOSSARY.md` in the same PR; Message/Route/Held/Takeover changes name laws M1–M10 (`scenarios/proofs.md`) and keep `proofs/messages` and `docs/messages.md` in sync.
- **Code**: UI elements use `apps/desktop/src/ui/` wrapping ui-sdk (apply rule 9 before custom machinery). Write zero new comments, doc comments included (`python3 packages/lint/scan.py comments` fails any ceiling bump); explain non-obvious whys in `docs/adr/`. Name tests after scenario IDs and verify every `then`-clause has an assertion in the test body (rule 10). After your final edit and before `gh pr ready`: run `just ready`, added/changed/named-failing test files (`pnpm --filter desktop exec vitest run <files>` or `cargo nextest run -p <crate> <names>`), `timeout 300 just test-web-since origin/main` (skip if `python3 loop/affected.py web origin/main` prints `all`), and `loop/rules.sh merge-loss origin/main`. Rerun any unrelated web failure once; if it still fails, name it in the PR body and push (`check` judges the full suite). Never run `vitest related`, a whole crate, or a whole suite manually. Merge commits needing conflict resolution carry an `Author-Agent` trailer. Visible UI changes meet D2/D5/D6 at `1512×950` dark (`.agents/data/harness.md`) with densest-seed failure text visible; run `just capture <ids>` (dark only) and leave uncommitted PNGs/videos in `artifacts/ux/<id>/` (workflow attaches them; never run `gh pr edit --attach`).
- **Filing** (L96): write Issue body to a file, run `python3 loop/orders.py check <file>`, write only on exit 0. A `Repair run` edits the Issue only and opens no PR.

## Build and fix runs

1. Branch from `origin/main` (unless continuing PR `#N` from `<!-- fix-exhausted` or `<!-- strike -->` comments: `git fetch origin pull/<N>/head && git switch -c <branch> FETCH_HEAD && git merge origin/main`). Commit spec/red tests first, push, open draft PR per `.agents/data/pr.md`.
2. Answer all `<!-- fix-exhausted` / `<!-- strike -->` / `"The screen sent it back to the loop"` notes without re-asking; a missing prerequisite becomes a scoped blocking `loop:work` Issue (`gh api -X POST repos/{owner}/{repo}/issues/<this>/dependencies/blocked_by -F issue_id=$(gh api repos/{owner}/{repo}/issues/<prereq> --jq .id)`; never block on a not-planned closed Issue). Widen Issue Scope yourself if needed; never edit scenarios unless the Issue orders it.
3. A run has 25 min (`deadline.py`); commit as slices pass (`keep` saves drafts for fix runs). Finish with the final-edit checks above, `gh pr ready`, and `gh pr merge --auto --merge`. Fix runs answer findings on the PR branch and, on every push, rewrite the body's owner's part to match the head (`.agents/data/pr.md`), never append to it (a body-only edit keeps the PR ready and triggers `after` to re-run review; no `just check`).

Stop only on an unresolved product decision no scenario, Item or `GLOSSARY.md` entry settles: leave a draft whose body opens with `Stopped: <question>`, consequence, and one recommendation (or `ask` if no PR exists).

## Review run

Input: task (`main` scenario text, Issue order), head checkout, `gh pr diff`, `.agents/data/gates.md`. Read-only (no push/post); on GitHub runners (`node_modules` + `pnpm`, no Rust/browser), run touched web test files (`pnpm exec vitest run <file>`) and cite output.

1. Verify `git rev-parse HEAD` matches task head, else reject.
2. Judge diff against recipes, scenarios, and `AGENTS.md` (name rule per defect):
   - **Scope**: own commits (`git log --no-merges -p origin/main..HEAD`), `loop/rules.sh merge-loss`, and `git show --remerge-diff <merge>` against task scenarios (never PR body).
   - **Reuse (rule 9)**: verify `Reuse:` against diff and cited sources; reject missing section or unexcused custom/workaround code.
   - **UI/Proofs/Contracts/Loop**: verify moved Checks hold; `just proofs` (`bend proofs/messages/PROOF.bend`) prints `ALL PROOFS CHECK` with no weakened `LAWS.bend`; probe new contract types/methods; confirm loop changes never bypass their own gate.
   - **Specify / Empty diff**: a `scenarios/`-only diff is a specification, whatever the Issue's `Mode`: judge it by the Spec recipe and reject it when it does not cover what the Issue asks, contradicts another scenario or cannot be built as written, after opening the scenarios that cover the same call or state; the Issue's code and tests come after the merge, so a named test that does not exist yet is no failing `then`-clause. Empty diff (no changed file): locate and run the checkout test whose body asserts each named `then`-clause; reject if missing or failing.
3. **Re-review**: re-derive earlier findings from this head first; drop any that no longer hold on the code/scenarios (never repeat on trust), then judge new commits.
4. **Verdict bar**: reject only real defects (broken rule/clause, wrong behavior, data loss, security). Taste/wording are `NOTE:` lines in an approve. Out-of-scenario findings on ordinary paths where clauses hold -> approve + one `FOLLOWUP:` block (`finding`, `file:line`, `failing input`) unless already listed. Rejects require ordinary-path reproduction or an always-reject defect (unselected item mutation/deletion, skipped destructive confirm, failing named `then`-clause, security defect, red required gate/`merge-loss`). Findings needing injected failures, pending replies, external writers, mid-edit unmounts (e.g. P11), or unchanged code from a prior review are `FOLLOWUP:`s.

Done: build/fix leaves a ready PR with auto-merge armed (or `Stopped:` draft); review returns `verdict`, `summary`, `fix` and `findings` per `.agents/data/gates.md`. Settle already-met Issues via empty `--allow-empty` `build/<Key>` PR with `Closes #<issue>` (or close as completed/not-planned if merged `build/<Key>` already covers or retired its scenarios). Only ask (`ask`) for observations only the user's Mac can produce (logged-in real `claude`, native `just app` behavior no Chromium check covers); read `macos-latest` test history via `actions: read`, and close Linux/Chromium-observed Issues as completed. `.agents/screen.md` routes non-empty `ask`s (L79).
