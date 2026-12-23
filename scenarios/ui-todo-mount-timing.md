# Todo row and drawer callbacks right after mount

Module: `apps/desktop/src/todos/` (TM12176a-b)

Scope: tests under `apps/desktop/src/todos/` only; no `.github/workflows/`, no `.agents/`. Source: #12176, from the review of PR #12175, which moved `registerOwner` (`TodoHeader.tsx`, `TodoDrawer.tsx`) and `failWith` (`OpenRow.tsx`, `Todos.tsx`) to `onSettled` timing without a test of the first moments after mount.

## Checks on main

1. Owner picker: `scenarios/ui-shelf-owner.md`; Todo row failure text: `scenarios/ui-todo-row.md`.
2. Test rules: `AGENTS.md`, rule 10.

## Acceptance

**TM12176a the owner picker opens straight after the drawer mounts.** Given a Todo opened in `TodoDrawer`, when the drawer's owner shortcut or `Owner` action runs in the same tick as the mount settles, then `registerOwner` has already handed the header's open function to the drawer and the owner picker opens anchored to the owner button, once (asserted in `tm12176a_the_owner_picker_opens_straight_after_the_drawer_mounts`, an existing `render` seam of `src/todos/`).

**TM12176b an action fails straight after the row mounts.** Given an open Todo row in `Todos`, when its action is refused in the same tick as the row mounts, then `failWith` has already handed the row's report function to `Todos` and the row shows the failure text, with `Rename` available to edit the title (asserted in `tm12176b_an_action_fails_straight_after_the_row_mounts`, using the U3754 refused-call seam).

Scope (policy): a test is added only if it fails when `registerOwner` or `failWith` is read before the child has settled; reuse the existing behavior-test seams, no new machinery, RPC, Token or glossary term. If either test cannot fail on the old timing, the PR says so on Issue #12176 and cuts it (rule 10).
