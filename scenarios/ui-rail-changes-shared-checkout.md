# UI: an Agent in the main checkout shows its changes on the Rail (U9463a)

Module: `crates/agents/src/worktree/` and `apps/desktop/src/rail/`. Id: U9463a. Work order: [#9463](https://github.com/saadshahd/roundup/issues/9463). Amends U7186c and CWL1 only where named. No Token, no field of `packages/contracts/`. Observer: a Rust test on Linux against temporary git repositories with a bare remote; Vitest against the fake App for the row.

**U9463a an Agent that changed and committed files in a Project without Worktrees shows the changes icon.** Given a Project with `worktrees` off, an Agent running in its main checkout on a branch it pushed, whose work (edits made by its file-writing tool calls or by shell commands such as `git mv`, `sed` or a formatter, then committed) differs from the merge base with the remote's main, and the remote's main not holding those changes, when `agent.ownedChanges {id}` arrives, then:
- **Commits count.** One group comes back for the checkout and its branch, listing every file the Agent's own calls wrote (a file-writing call, or a shell call per OSW1) that differs between the checkout's HEAD at the Agent's first write (U8041a's start commit) and its current tree, committed or not, and none the Base's upstream holds (CWL1b). A file another Agent or the user changed and committed is not listed (SCW1, `scenarios/shared-checkout-writes.md`). Test: `u9463a_a_shared_checkout_lists_the_files_its_commits_changed` (`crates/agents/src/worktree/`, real `git`, a bare remote, a file written by a recorded edit and one by a recorded shell call, both committed, and a file another hand committed).
- **Icon.** The Agent's Rail row shows the changes icon, named with that count (U7590d), and activating it opens Changes on that group (U7186c, CWL1c). Test: `u9463a_the_row_of_a_shared_checkout_agent_shows_the_icon` (`apps/desktop/src/rail/`, Vitest on the fake App, an Agent with no Worktree).
- **Nothing left.** An Agent whose files the remote's main already holds shows no icon (CWL1b). Held by `cwl1b_nothing_left_lists_nothing`, unedited.
- **Why none.** A row with no icon for an Agent in a shared checkout whose `agent.ownedChanges` read failed shows the failure with Retry as U7186c's Failure clause says; a row with nothing left shows nothing. Held by `u7186c_a_failed_read_shows_retry_and_no_count`, unedited.

Checks on main (numbered references, not claims that this specification implements them):

1. `scenarios/ui-agent-changes.md`, U7186c and CWL1: the icon, count and what lists.
2. `scenarios/ui-changes-remote-main.md`, U8041a: the start commit of a group on the default branch.
3. `crates/agents/src/worktree/owned.rs`, `owned_groups_since`: the read this widens.
