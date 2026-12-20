---
name: delete-comment
description: Sweep every comment out of one module folder: delete the stale and tautological ones, file the excuses as Issues, move decisions to ADRs, then lower the comment ceilings. Use when asked to delete comments, sweep a folder for comments, or when `scan.py comments` reports a ceiling to lower.
---

Comments are banned (T9440a). Every existing comment is debt in `packages/lint/debt.json`, per file. This sweeps one module folder and lowers that debt. It changes no behaviour.

Take one folder. List its comments:

```sh
python3 packages/lint/scan.py comments --list <folder>
```

A comment a tool reads is no comment and never appears in the list (`packages/lint/README.md` holds the allowlist). A comment a tool reads that the list shows is missing from `DIRECTIVES` in `packages/lint/comments.py`: add it there and to the README table; do not delete it.

Sort each comment into one of four, by reading the code beside it:

| Class | Test | Action |
| --- | --- | --- |
| Tautology | Says what the code already says | Delete it. Where the name was too weak to say it, rename the identifier in the same PR only if the rename touches nothing outside the folder |
| Stale | Refers to code or behaviour that is no longer true | Delete it |
| Excuse | Lets a hack stand: "for now", "workaround", "TODO", "HACK", a reason to skip the proper fix | Delete it and file an Issue |
| Decision Record | Explains an important decision the code cannot show: why this and not the obvious alternative | Move it to an ADR, then delete it |

When two readings fit, pick the lower row of the table that does not lose a reason someone needs.

Excuses: group alike hacks into one Issue, one per cause, not per comment. Read `.agents/data/work.md` and `docs/agents/issue-tracker.md` first: an open Issue the user files starts a Builder run at once. The Issue names each file and line of the hack, the proper fix and its done condition. File it with `gh issue create`, then delete the comments.

Decision Records: one ADR per decision, not per comment, in `docs/adr/`. Number it one above the highest file there (the gap at 0010 stays), named `NNNN-<slug>.md`, in the shape of the others: `# Title`, `Status: Accepted`, `## Decision`, `## Considered`, `## Why`, `## Notes`. Write the Decision first; a reason, an alternative and a measure from the comment go under Considered and Why. The code carries no pointer to it, because a pointer is a comment.

Then lower the ceilings:

```sh
python3 packages/lint/scan.py comments
```

Each `shrink ceiling to actual <path>: <n>` line names a `comments` row in `packages/lint/debt.json` to set to `n`; each `stale exception` line names a row to delete (the file is at zero). Run it again until it exits 0. The last output line reports the remaining debt.

Keep the PR to the one folder and about 2000 changed lines; a folder over that splits by subfolder, one PR each. Changing no behaviour means: the diff removes only comment lines and those lines `--list` printed (plus the rename a Tautology allowed), the folder's lints pass and the tests of the touched files pass. Measure before and after with `python3 packages/lint/scan.py comments --measure` and put both totals in the owner's part of the PR body (`.agents/data/pr.md`); the Issues filed, the ADRs written and a `Scenarios: T9440a` line go in its For Agents section.

The frozen paths (`loop/`, `.github/workflows/` except `check.yml`, `.agents/`, `AGENTS.md`, `scenarios/loop-*.md`) go in a separate PR that only the user merges; never mix them with another folder.
