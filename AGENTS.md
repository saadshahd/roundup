# AGENTS.md

roundup is built by agents in a loop. Code identifiers and RPC methods use `GLOSSARY.md` terms (or add one in the same PR); App copy uses its user labels. Before specifying, implementing or reviewing behavior, read `PRINCIPLES.md` and derive the applicable Gates and Observers.

## The loop

Work orders are GitHub Issues (`.agents/data/work.md`); `scenarios/` holds acceptance only. Every unattended run executes routine engineering work under recorded direction; review judges each proposed change, and the user answers only `flag:needs-user` questions (L79) and required Mac observations.

The loop machinery is frozen (L118): only the user changes `.github/workflows/` except `check.yml`, `.agents/` except `data/journey.md` and `data/harness.md`, `AGENTS.md`, `scenarios/loop-*.md` and `loop/` except the helpers `check.yml` and the justfile run.

Builder and QA runs are one-shot GitHub Actions jobs triggered by events; role prompts live in `.agents/<role>.md`, skills in `.agents/skills/`, and on-demand data in `.agents/data/`.

| Step | Who, where | Skills |
|---|---|---|
| 1 Ask | User sets direction, files work Issues, and thumbs-ups loop-App Issues; a build run specifies keyless/unwritten Issues (L34) | — |
| 2 Build | `build.yml` (L23): on `check` completion on `main`, hourly, on Issue events; one Builder run per ready Issue | prime; spec: to-spec, grill-with-docs, anchor; seam: codebase-design; tdd; UI: emil-design-eng, taste-skill; motion: animate |
| 3 Review | `review.yml` (L24) & `critic.yml` (L103) once `pre` passes on a ready PR head, alongside `check` lanes; `fix.yml` (L82): up to 3 fix runs | review, judge |
| 4 Merge | GitHub auto-merge on `check`, `rules`, `review`, `critic` (L46) | — |
| 5 Observe | `qa.yml` (L66) sweeps `main` every 6 h; `design-critic` on request | review-animations, break-ui, taste-skill |

## Rules

1. **Done**: merged via PR once required checks pass on head (L46), and `.agents/data/pr.md` + `.agents/data/gates.md` hold.
2. **Slop**: `just check` passes, with no public function lacking a test or caller.
3. **PR size**: one module directory (~2000 changed lines), or across directories when an API change and all callers must change together.
4. **Contract change** (`packages/contracts/`, RPC method, App seam command, U4 tokens): follow `.agents/builder.md` Contract recipe; every caller changes in the same PR.
5. **Reviewer input**: diff, scenario, `AGENTS.md`, earlier `VERDICT:` comments and checkout only — never author rationale.
6. **Vocabulary**: no `GLOSSARY.md` _Avoid_ word in a public name outside `crates/agents/src/claude_code/`.
7. **Perf**: cold start < 300 ms, keystroke-to-render < 16 ms p95, 10 idle agents < 150 MB extra RSS; `just perf` fails >10% regression (`docs/perf.md`).
8. **Visual change** (`apps/desktop/src`): names moved Checks, uses Tokens only, and regresses no Check passing on `main`.
9. **Reuse first**: before adding a module, UI pattern (dialog, menu, tooltip, tabs, tree, drag, toast, focus, shortcuts), parser, protocol, store or clock helper — in a new file or existing-file edit — check installed dependencies (`package.json`, `Cargo.toml`) and the platform (web, Tauri), then research external libraries. PRs adding such machinery under `crates/*/src/`, `apps/desktop/src/` or `loop/` require a `Reuse:` section naming >= 2 maintained libraries with source links, release/maintenance evidence, the chosen pick, and specific rejection reasons (missing capability, license, size, Rule 7, or stale releases; never "we can write it quickly"). Re-implementing an installed/platform feature or working around it (`!important`, synthetic events, DOM clones) fails review unless `Reuse:` names the missing capability.
10. **Tests earn their place**: keep a test only if it uniquely fails when its scenario breaks. Cut from any added/edited test file (naming the remaining test or retired scenario): tests with no assertion, checking only a test double, duplicating another proof, or rereading workflow/justfile/prompt text without pinning a token, permission or merge-gate boundary; plus tests caught by compiler/typecheck/lint, asserting only a copied constant/default/label/config, starting a process/browser/daemon/PTY/real `claude` when a lighter test fails for the same break, or running >5 s on CI when unnecessary. No coverage target exists. UI tests check behavior, roles, call counts and contracts only — layout, sizing, spacing, color and exact copy belong to the design critic.

## Conventions

- No scenario, no work; name tests after their scenario (`fn t3_…` proves T3).
- Work in your own worktree/branch against `main`; run `pnpm install` before pushing; end build/fix runs with `just ready`, touched test files, named failing tests, and `timeout 300 just test-web-since origin/main` (unless `loop/affected.py web` prints `all`).
- Red `main`: fix forward via PR; never revert merges or weaken tests.
- Regenerate `packages/contracts/generated/` from `crates/contracts`, never hand-edit.
- Never push directly to `main`; user-facing text (`needs-you`, PR body, report) uses `reduce` + `show-me`.

## Agent skills

- **Issue tracker**: GitHub Issues, as work orders; see `docs/agents/issue-tracker.md`.
- **Triage labels**: none but `wontfix`, since an open Issue the user files is already queued (L34); see `docs/agents/triage-labels.md`.
- **Domain docs**: single-context, `GLOSSARY.md` and `docs/adr/`; see `docs/agents/domain.md`.
- **ui-sdk**: before using ui-sdk, follow the `ui-sdk` skill and read `apps/desktop/node_modules/@ui-sdk/solid/docs/llms.txt`. To build a new component, also search `docs/core.md` there by heading, and read `rendering.md` beside it.
