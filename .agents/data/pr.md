# PR

Data for Builder runs: a build or fix run writing a PR.

## Title and body

The title starts with the Issue's scenario ids. The body has two parts: the owner's part, then a For Agents section.

**The owner's part** is what the owner reads to merge or not, and holds nothing else (L127); write it with `reduce`:

1. `Stopped: <the question>`, its consequence and one recommendation, first, on a draft its Builder leaves on a question only the user can answer; the end of its run screens it like an `ask` (L79, L81).
2. One line `Before: <what happened>. Now: <what happens>.` naming what changes for the owner or the loop in `GLOSSARY.md` terms and App labels. It holds no path, code identifier, test name, scenario id or Issue number.
3. At most two more sentences, only for what the owner must weigh before merging: a behaviour no test observed, a case left as it is, a cost.

Draw no picture of the screen: the workflow attaches a UI change's captures after the body (L23). A `show-me` view and the `🤖 Generated with` line go in the For Agents section.

**The For Agents section** ends the body: `<details><summary>For Agents</summary>`, a blank line, its lines, a blank line, `</details>`. Every line the loop, review or critic reads sits here, each at the start of its own line:

- `Closes #<issue>` or `Refs #<issue>` and `Scenarios: <ids>`: after every run the loop writes both lines at the top of this section, `Closes` when the PR delivers all its Issue's scenarios (a change outside `scenarios/`, and every test each scenario's paragraph names, for a paragraph naming none after its id, one added after the id, or every test it names, where the PR adds a named test) and its `Done when` needs no Mac observation, else `Refs` (L82; an Issue that awaits a Mac observation gets `flag:needs-mac`), so write neither; write `Closes #<issue>` yourself only where that rule cannot see the acceptance: a specification Issue, or an empty PR over merged work.
- A `Principles: <ids>` line only when a `PRINCIPLES.md` id applies.
- `Reuse:` section (rule 9), required when the diff adds a file under `crates/*/src/`, `apps/desktop/src/` or `loop/`, or adds rule 9 machinery to an existing file; name candidates, the installed dependency or platform feature checked first, and the selection/rejection evidence.
- `Moves: D<n>, …`, or `Moves: none`, for a change under `apps/desktop/src` (rule 8).
- `Parked: <the block>` on a draft a fix run parks (L82); the loop, never the run, ends it with `Main: <sha>`.
- Then only what an agent needs and CI does not show: how the change works, tests added, a named failing test, paths. No Proof, labels, history or boilerplate.
- A `show-me` view when the change alters a flow, a call order, a set of states, a file layout or a side-by-side comparison, and the `🤖 Generated with` line.

## Commits and branches

- Every authored commit carries `Author-Agent: <id>` (`human-saad` for the user's own) in its final trailer block, with no blank line before `Co-Authored-By` or another trailer. No check requires it.
- A Builder's branch is `build/<key>`, named by its Issue; fix runs push to it. Historical spec-only PRs do not mark implementation done (L23).
- Issues merge in their native blocked-by dependency order. A stacked PR (its scenario says "after X" or "may stack") branches from its base, touches no file the base touches, and merges after it.
- Behind `main`: merge `origin/main` in (a stacked branch merges its base first), the lints and your files' tests as `.agents/builder.md` says, push; never rebase a branch with a review in flight.
- Lockfile conflict: take main's file and regenerate (`git checkout origin/main -- Cargo.lock && cargo update -w`; `git checkout origin/main -- pnpm-lock.yaml && pnpm install`), committed with the merge.
- A row needing `packages/contracts/`, `GLOSSARY.md` or the App seam changes them in its own PR, by the Contract recipe of `.agents/builder.md`.

## Audit PR

Every scenario id has a test prefixed with its lowercase id (`L` ids: `L<n>` in `loop/*.test.sh`), except W1 (`just check`) and F1, F7 (spike records). An audit adds one test per clause no test asserts, with an id, clause, test table in the PR; it changes no scenario or behaviour and creates or updates a work Issue for each unmet clause. When merged PRs already assert every clause, of an audit or any other Issue, the PR is one empty commit with `Closes #<issue>` and that table.
