# Every file the Changes list names opens (CHO1a–CHO1k)

Module: `crates/agents` (`src/worktree/owned.rs`, `src/lane.rs`, `src/claude_code/toolcall.rs`), `crates/contracts` (`OwnedGroup`, `OwnedGroupKey`, `FileComparison`), `apps/desktop/src/changes/` (callers). Ids: CHO1a, CHO1b, CHO1c, CHO1d, CHO1e, CHO1f, CHO1g, CHO1h, CHO1i, CHO1j, CHO1k. Work Issues: [#12566](https://github.com/saadshahd/roundup/issues/12566), [#12567](https://github.com/saadshahd/roundup/issues/12567). Terms: Agent, Worktree, Base, Daemon, Changes, Owned changes, Changed file (`GLOSSARY.md`). Owner, 2026-12-25: "why do i always get that shitty changes view that most of time fails, why did you show me the icon in first place if there are no changes". Today the list and each file read work out the Agent's branch, Base and limits separately, so the list names files that `agent.compareFile` refuses, and the App shows every refusal as "This file cannot be shown."

Amends: U7186a and U7853a where they key a group by `{repo, branch}` (a group is keyed by its checkout folder and Base commit); U2540a where it refuses a symlink or a submodule (both open).

Contract change (rule 4): `OwnedGroup`, `OwnedGroupKey` and `FileComparison` change; every caller changes in the same PR: the `group_worktree` callers (call paths, repeats, spots), notes and `reachKey`, `scenarios/rpc.md` and `GLOSSARY.md`.

Policy, Must not: no refusal reads as "no changes" or as a refused file when git only ran out of time; no file is listed that its read then refuses; no new timer or file watcher; the 3 s git bound and the 4 MiB limit stand.

**CHO1a a listed file opens after the branch is switched, renamed or detached.** Given a group the list named, whose Agent's checkout then has its branch switched, renamed or detached (a rebase stopped half way included), when `agent.compareFile` reads a file of that group, then it reads from the checkout folder and Base commit the group carries and never from the branch's name, and the file opens. It still refuses (`unsafe_path`) a checkout the Agent did not write in and a Base that is not a commit there. A file that no longer differs says so, as today. Test: `cho1a_a_listed_file_still_opens_after_the_branch_moves` (`crates/agents/tests/`, real temporary git repositories with an origin; switch, rename and detach), and `cho1a_a_checkout_the_agent_did_not_write_in_is_refused`.

**CHO1b every listed entry opens.** Given a change that holds a new symlink or a file replaced by one, a folder replaced by a file, a submodule, a nested repository, a file without read permission, or text over 4 MiB, when `agent.compareFile` reads each listed entry, then none answers `unsafe_path`: a symlink shows its target as its text; a submodule shows its old and new commit; a file deleted because its folder became a file or a symlink reads as deleted; a nested repository, a file without permission and a file over the limit each answer with their own kind. `unsafe_path` stays for a path that leaves the checkout. Test: `cho1b_every_listed_entry_opens` (`crates/agents/tests/`, one real repository per kind), and `cho1b_a_path_that_leaves_the_checkout_is_still_unsafe`.

**CHO1c a git that runs out of time answers `worktree_failed` and names the bound.** Given a git that exceeds its bound, when the list or `agent.compareFile` reads, then each answers `worktree_failed` naming the bound, never `unsafe_path`, an empty list or "no changes"; the Changes icon does not go for it. Given a Worktree folder that was removed, then the file read answers `worktree_missing` and the list still leaves the files out (U7186a). Test: `cho1c_a_slow_git_is_never_told_as_a_refused_file_or_as_no_changes` (`crates/agents/src/worktree/owned_tests.rs`), and `cho1c_a_removed_worktree_answers_worktree_missing_for_the_file_and_leaves_the_list_empty`.

**CHO1d Retry on a refused file reads the list again.** Given a file the view refused, when the owner presses Retry, then the App calls `agent.ownedChanges` first and then `agent.compareFile` with the group the new list holds for that file, never the old group. A file that left the list says what U7675c says. Test: `cho1d_retry_on_a_refused_file_reads_the_list_again` (`apps/desktop/src/changes/`, fake App whose branch moves after the list was read), and `cho1d_a_file_that_left_the_list_says_so_on_retry`.

**CHO1e opening Changes reads the list again.** Given a kept list for an Agent, when the owner opens Changes from the icon, then the App calls `agent.ownedChanges` once at the open; the kept list stays drawn until the new one lands, with no blank and no shift; when the new list is empty the view says so (U7675a) and the icon goes. No timer is added. Test: `cho1e_opening_reads_the_list_again` (`apps/desktop/src/changes/`), and `cho1e_the_kept_list_stays_until_the_new_one_lands`.

**CHO1f a call that writes or runs a command reads the list again when it ends, also when another call began first.** Given two tool calls running in one Agent, when the one that began first ends, then the Daemon sends one `agent.toolCall` event naming that end (state `done`, its `started`), and the App reads the list again as for a call that ends alone. Test: `cho1f_an_end_of_a_call_that_is_not_the_newest_is_sent` (`crates/agents/src/claude_code/toolcall.rs`: two calls begin, the first ends, one event names its end), and `cho1f_a_bash_call_that_ends_after_another_began_reads_the_list_again` (`apps/desktop/src/changes/`, sends that event).

**CHO1j a list that fails keeps the last good list and its icon.** Given a kept list, when `agent.ownedChanges` answers an error, then the kept list and the icon stay, and the failure is told as today (U7186a). Test: `cho1j_a_failed_list_keeps_the_last_good_list_and_its_icon` (`apps/desktop/src/changes/`).

**CHO1k each kind of refusal has its own words, and Retry shows only where a second try can help.** Given a refused file read, then the view says:

| Refusal | Words | Retry |
|---|---|---|
| over the limit | `Too large to show here.` | no |
| no permission | `roundup has no permission to read this file.` | yes |
| nested repository | `This folder is a repository of its own.` | no |
| git ran out of time | `git took too long to answer.` | yes |
| folder removed | `<Agent>'s folder no longer exists` (U7675a) | yes |

`This file cannot be shown.` stays only for a path that leaves the checkout. Amends U7675b, U7854e and `u7675_states.test.tsx`, which expect that sentence for every refusal. Test: `cho1k_each_refusal_has_its_own_words_and_retry_only_where_it_can_help` (`apps/desktop/src/changes/`, one row per kind), and `cho1k_a_path_outside_the_checkout_keeps_the_old_sentence`.

Amends U7186c "Refresh": opening the view and Retry also read the list; no timer is added.

**CHO1g a list asked for during a running read shows what changed since.** Given a list read in flight (`lane::Join`), when another list is asked for, then at most one more read runs, started after the ask and shared by every caller that asked meanwhile; none receives the older read. Test: `cho1g_a_list_asked_for_during_a_read_shows_what_changed_since` (`crates/agents/tests/`).

**CHO1h one file read starts at most 2 git processes.** Given a change of 1 and of 30 files, when `agent.compareFile` reads one file, then it starts at most 2 git processes in both, since the list already knows the file's status and old path. File reads run through the git lane, and time spent waiting for the lane does not count against the 3 s bound. Test: `cho1h_a_file_read_starts_at_most_two_git_processes` (`crates/agents/tests/`, counts the processes with `rpc::busy` spawn rows), and `cho1h_lane_wait_is_not_counted_against_the_bound`.

**CHO1i each refused read writes one log line.** Given a list or file read that answers an error, when it answers, then the Daemon writes exactly one log line holding the method, the error code and its cause; a read that succeeds writes none. Test: `cho1i_a_refused_read_writes_one_log_line_with_its_code_and_cause` (`crates/agents/tests/`).

Observer: Rust tests on Linux against temporary git repositories; Vitest against the fake App for the callers. Never a native Mac capture.

Regression Checks on main: every U7186, U7853, U7955, U8041 and OSW test passes unchanged, except where Amends above says otherwise.
