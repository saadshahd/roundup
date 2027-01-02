# Workstream changes: the Workstream's row shows what its Agents handed to it (WHC1a–WHC4c)

Module: `crates/agents` (`src/worktree/`, `src/tool_git.rs`, `src/opencode/launch.rs`, Rail store, a new migration), `packages/contracts/` and every caller, `apps/desktop/src` (`rail/`, `changes/`). Ids: WHC1a, WHC1b, WHC1c, WHC1d, WHC2a, WHC2b, WHC2c, WHC2d, WHC2e, WHC3a, WHC3b, WHC4a, WHC4b, WHC4c, WHC4d, WHC4e. Work Issue: #13462. Observer: Rust tests on temporary git repositories and recorded hook payloads for Parts 1 to 3; Vitest against the fake App for Part 4. None starts a real Engine.

Owner: the Workstream's Door owns the changes its Agents hand to it. While an Agent works, its own Rail row shows what it changed; when its turn ends, those changes join the Workstream's record, which never depends on git state. A Mode collects nothing: it is fire and forget plus query on demand.

Amends: CWL1 and CWL1b (`scenarios/ui-agent-changes.md`): the rule that an icon never opens a view with nothing to act on stays for an Agent's own row and a Mode's; a Workstream's row lists files that have landed. U7186c and U7186e: on a Workstream's row the icon counts the record's files, each once, and Refresh gains the events of WHC4c. U7590a (`scenarios/ui-rail-fixed-marks.md`): a Workstream row uses its `changes` slot only while its own icon exists and gains no Todos ring. RRT4 (`scenarios/ui-rail-row-columns.md`) and #12404's places: the Changes icon on a Workstream row takes the place nearest the age, the unread dot and the other marks start one place further left and hold it at rest and on hover; Group and Extension rows hold none; U7590d stands. U7672b, U7853a, U7952a, U7955a, U8041a, U8041b (`scenarios/ui-changes-remote-main.md`) hold for Agents; a Workstream's list and diffs read the record, not a checkout or the remote's main. `scenarios/rpc.md` and `docs/worktrees.md` change in Part 3. Contract change (rule 4): `agent.ownedChanges` and `agent.compareFile` gain Workstream answers, and **Workstream changes** joins `GLOSSARY.md` in Part 1; "hand off" is only the owner's word and appears in no code name (`agent.handoff`, `todo.hand` and `todo.listHanded` mean other things).

## The rule

1. While an Agent of a Workstream works, its own Rail row shows what it changed, as today.
2. When it hands off, its changes join the Workstream's record. The Workstream's row shows one Changes icon for everything handed to it plus what its Door changed itself; one view lists each file once, with the Agents that changed it.
3. The record runs from before the work to its result and never depends on git state. A commit, push, PR, merge, landing, or a removed or discarded Worktree never empties it, and every listed file still opens its diff.
4. A Mode collects nothing. Its row shows only what it changed itself; each child keeps showing its own.

## Decided cases

"Turn end" is any end of an Agent's turn: idle, done, error or stopped. "Pending" is a write stored but not yet handed off. Every case below is asserted by the test of the scenario named with it.

- **What hands off (WHC2a).** Every turn end, at once, with or without a report. A turn held open by a permission prompt or a question tool has not ended; one that ends and then waits on the user, a wake or background work has. Removal, Clear done, a Rail move (`rail.move`) and a continuation on another Engine first hand off what is pending. There is no timer.
- **The Agent's own row (WHC3a).** Unchanged after hand-off: it keeps `agent.ownedChanges` and CWL1.
- **The Door's own writes (WHC2a).** Join the record when each write ends, without waiting for a turn end.
- **Prompted again (WHC2b).** New writes show on the Agent's row and join at the next turn end; the file keeps its first "before" and takes the new "after".
- **Two hands, one file (WHC2b).** One row naming both. In one checkout, one diff from the earliest "before" to the latest "after"; in different checkouts, one row whose diff has one part per checkout.
- **Changed, then put back (WHC2b).** A part whose "before" equals its "after" is left out; a file with no part left is not listed; a later change lists it again.
- **A file renamed (WHC2b).** A deletion and an addition.
- **Another hand or Workstream (WHC2b).** Each Workstream lists a file only if its own Agents wrote it; foreign bytes show only when they were in the file by the time of this Workstream's last write.
- **Where a write goes (WHC2c).** A grandchild hands to the nearest Workstream above it. An Agent moved out leaves what it wrote with that Workstream; one moved in brings only what it writes after the move. A Group collects nothing, and its Agents hand to the Workstream above. `rail.move` refuses to move a Mode; a Mode that sits under a Workstream because its root Agent became one, and everything below it, hands nothing up.
- **Worktree and shared checkout (WHC2b).** One list, keyed by repository and repository-relative path.
- **Restore, successor, restart (WHC2d).** Removed then restored, the record goes and returns with it. A successor takes the whole record (WS10322a). The record is stored before it shows; at start, pending writes of an Agent no longer in a turn are handed off.
- **Earlier rows and conversion (WHC2e).** Once, at the first start with the new store: for each path in `facts.edits`, "before" is the file at its start commit in `facts.starts` and "after" is the file on disk; if the folder is gone, the file in `refs/roundup/saved/<agent id>`, else at the tip of the Agent's own branch. A side that cannot be read leaves the file out, never guessed. All of an Agent's old paths go to the Workstream it sat in at that start. An Agent turned into a Workstream enters its earlier writes once by the same fill, reading the file as it is that day.
- **Engines (WHC1c).** Claude Code, Codex, OpenCode and agy behave the same. An Agent on a Machine or in GitHub CI hands nothing; its own row stays as it is.

## How before and after are kept

- **Entry.** One per Workstream, Agent, checkout and file: the git blob ids of "before" and "after" (none for a file that did not exist), the Agent's name at that time and, apart from the handed "after", the newer pending "after" if any, so a second turn leaves what was handed in view until it ends. Line counts of each part are computed in process and stored whenever its handed sides change.
- **Before.** The bytes just before the Agent's first write to the file in that Workstream, read while the before-tool hook waits for its answer (as OSW1's shell listing does). Each Engine's before event gives the path of a file tool (for a patch, from the patch text), and OpenCode's plugin sends that event for `write`, `edit` and `patch`. If no read happened, such as a parked Signal, the file at the start commit in `facts.starts`; a file unmerged at its first write uses the file at HEAD, never conflict markers.
- **After.** The bytes when each write call ends. Apart from WHC2e's fill, nothing reads the checkout later.
- **Shell calls.** SCW1 to SCW4 decide which paths a call changed; the listing that hashes changed files before and after the call also stores them. A file clean before the call takes its "before" from the checkout's HEAD at that moment.
- **Git's own rewrites are not writes.** This narrows what a shell call adds to the record, never what `agent.ownedChanges` lists. A call that added entries to the checkout's HEAD reflog has as writes (a) paths in commits whose entry starts `commit:`, `commit (amend):` or `commit (initial):` where the committed bytes differ from the bytes before the call ("after" is the committed bytes), and (b) paths whose new bytes differ from the new HEAD. After a merge that was not committed (`--no-commit`, `--squash`), or a merge, cherry-pick, revert or rebase stopped on a conflict, a path whose new bytes equal its index entry, or that is still unmerged when the call ends, is not a write. A call that ends a conflicted merge (`commit (merge):`) writes only paths unmerged before it. A call that changed `refs/stash` writes none of the paths in the stash pushed, popped or dropped. So a stash or a command that moves HEAD never sets a file back; `git checkout -- <file>` does. Committing another hand's edit, or merging a child's branch, makes nobody its author.
- **Where.** Blobs live in the repository the file belongs to, held by one ref per Workstream, `refs/roundup/changes/<workstream id>`, beside `refs/roundup/saved/…`; the ref is local and never pushed. Entries sit in one new table in the Project's store (`crates/agents/migrations/`). Versions between the two kept lose their ref and git's gc drops them.
- **Never stored or listed.** Files git ignores and files outside the Project's repositories (CWL1a). A file over `CONTENT_LIMIT` (4 MiB) is hashed and listed, its bytes are not stored, and it opens as "Too large to show here."
- **Lifetime.** The record and the ref live as long as the Workstream's row or its removal record (`rail_deletions`), which Restore needs. No deletion code is part of this work; whatever later deletes a removal record must delete both.
- **Cost.** Work happens only when a write call starts or ends or a turn ends: no timer, and no git process for a Rail row or a tree read. Only the Agents and Door of a Workstream store content; a Mode, its children and root Agents store nothing new.

## Part 1, `crates/agents`: keep the content

An entry goes to the nearest Workstream above the Agent and starts as pending.

**WHC1a both sides outlive git.** Given an Agent in a Workstream that edited a tracked file, created one and deleted one, when the work is committed, merged and pushed to a bare remote, the checkout switches branch, the Worktree and branch are deleted, and `git gc --prune=now` runs, then both sides of each file read back byte for byte. Test: `whc1a_both_sides_outlive_commit_merge_and_removed_worktree`.

**WHC1b git's own rewrites are not writes.** Given a file the Agent changed, when later shell calls run each of checkout, pull, merge, a merge stopped on a conflict, a squash merge, rebase, reset, stash and stash pop, then its "after" is unchanged and no other path is recorded. Given one call that edits a file, commits it and checks out `main`, then the record holds the committed bytes. Given one that commits a file another hand edited, then that file is not recorded. Given `git checkout -- <file>`, which adds no reflog entry, then "after" is the restored content. Test: `whc1b_git_rewrites_are_not_writes`, one case per command.

**WHC1c every Engine.** Given recorded before and after payloads of each Engine for a file tool and a shell call, when they arrive in order, then the record holds the content from before the call and after it. Test: `whc1c_each_engine_keeps_before_and_after`, one case per Engine and tool kind; and `whc1c_the_opencode_plugin_sends_the_before_event_for_its_file_tools`.

**WHC1d nothing extra is stored.** Given a write to an ignored file, to a file over the compare limit, by a Mode's child and by a root Agent, when each ends, then no blob is stored, and only the oversize file is recorded, marked too large. Test: `whc1d_ignored_oversize_and_outside_writes_store_no_content`.

## Part 2, `crates/agents` (Rail store): hand off

It turns pending entries into handed ones and moves, keeps or restores them with the Workstream.

**WHC2a every turn end hands off.** Given two Agents of a Workstream that wrote 21 and 2 files with one in both, when both turns end idle with no report, then the Workstream's record lists 22 files. Given an Agent mid-turn, then its writes of this turn are absent, what it handed earlier still shows, and the new ones appear once its turn ends as done, error or stopped, or it is removed, cleared, moved out or continued on another Engine. Given a Door mid-turn, then its finished write is present. Test: `whc2a_every_turn_end_hands_off`, one case per ending.

**WHC2b one file, one row.** Given the cases "Prompted again", "Two hands, one file", "Changed, then put back", "A file renamed", "Another hand or Workstream" and "Worktree and shared checkout", when the record is read, then it answers as Decided cases says. Test: `whc2b_one_file_by_several_hands`, one case each, with one checkout and with two.

**WHC2c who collects.** Given a grandchild, an Agent in a group, an Agent moved in and one moved out, when their turns end, then each write is in the record of the Workstream it was made in and no other. Given a Mode's child, then no record exists. Test: `whc2c_writes_go_to_the_workstream_they_were_made_in`.

**WHC2d the record follows the Workstream.** Given a record, when the Workstream is removed and restored, is continued by a successor, or the store reopens after a restart, then the same files and both sides come back, and a pending write of an Agent no longer in a turn is handed off. Test: `whc2d_the_record_survives_restore_successor_and_restart`.

**WHC2e earlier rows.** Given stored `edits` and `starts` with the folder present, with only the branch left, and with neither, when the new store first opens, then the first two are listed and the third is not; a second open adds nothing. The same fill runs when an Agent becomes a Workstream. Test: `whc2e_earlier_rows_fill_once_from_what_is_left`.

## Part 3, `packages/contracts/` and every caller: read it

No new method.

**WHC3a list.** Given a Workstream's id, when `agent.ownedChanges {id}` arrives, then it answers from the record: one list per repository (the group fields that name a checkout, branch or base do not apply), each file once, with its parts (each with its Agents' names, its "before" and "after" ids and its line counts), landed files included, and no git process starts. Given an Agent's or a Mode's id, then the answer is as before. Test: `whc3a_a_workstream_answers_from_its_record`.

**WHC3b open.** Given a listed part whose checkout is gone, when `agent.compareFile` names that part by its repository, path and two blob ids (one is absent for an added or deleted file), then both sides come from the stored blobs. Given ids the record does not hold for that Workstream and path, then it refuses with `unsafe_path`. Test: `whc3b_a_listed_part_opens_without_its_checkout`.

## Part 4, `apps/desktop/src` (`rail/`, `changes/`): show it

**WHC4a icon.** Given a Workstream with 22 files in its record and its children folded, when the Rail draws, then pointing at its row, or keyboard focus on it, shows one Changes icon in the row's existing `changes` slot, with no number, named `22 changed files`, and no other mark moves; pressing it, or `leader.changes` on that row, opens the Changes view on the record. Given none, or a group row, then no icon; a failed read behaves as on an Agent's row (U7186c). Given a Mode whose children changed files, then its row counts only its own. Test: `whc4a_a_workstream_row_opens_what_was_handed_to_it`.

**WHC4b view.** Given a file two Agents changed in two checkouts, when the view opens, then its title is `Changes: <Workstream name>`, the file is one row naming both, and its diff shows one part per checkout, each naming its Agent. A note goes to the Door, belongs to one part, and is found again by that part's ids. The view calls no method that reads a live checkout through `group` (`agent.repeatScan` and the rest of U7955a) and offers no control that needs one, opening the editor and fetching the remote's main included. Test: `whc4b_one_row_names_each_agent_and_shows_each_part`.

**WHC4c refresh.** Given a Workstream row on the Rail, with or without an icon, then the record is read once when the row first draws, and once more when a turn ends in any Agent below it, a Door write ends, or an Agent below it is removed, restored, cleared or moved; with no such event it is not read again. Test: `whc4c_the_record_is_read_on_events_only`.

**WHC4d a sent note is judged by its own part.** Given a file with two parts (two checkouts) and a note already sent from part 2, when part 1 draws, then the note is not drawn in part 1 and is not marked outdated there; part 2 draws it, judged against part 2's own reader and revisions. Given part 2's file then changes on disk, then the note is marked outdated in part 2 only. Test: `whc4d_a_sent_note_belongs_to_its_own_part`.

**WHC4e a removed part leaves no reader.** Given a file with two parts and a note sent from part 2, when part 2 disappears from the record while the file stays (part 1 remains), then the note is drawn in no part and is not judged against part 2's last-drawn reader; it is marked outdated nowhere, and when part 2 returns it is judged against its new reader and revisions. Test: `whc4e_a_removed_part_is_not_read_for_its_notes`.

Out of scope: a redesign of the Changes view or the Rail, any other content in the record (PRs, commits, reports), a way to clear it by hand, and Agents on a Machine or in CI.

Regression: an Agent's own row, its `agent.ownedChanges` answer and CWL1's tests are unchanged; SCW1 to SCW4, OSW1 to OSW5, A7494a to A7494e and DS9740 keep passing.

Order: one PR per part, 1 to 4, each naming #13462 with `Refs`, the last with `Closes`; each lands with its own scenarios' tests. Part 1 adds **Workstream changes** to `GLOSSARY.md`.

Checks on main (numbered references, not claims that this specification implements them):

1. `scenarios/ui-agent-changes.md`, CWL1a and CWL1b: the Project-repository and nothing-left rules; `crates/agents/src/worktree/owned.rs`: `agent.ownedChanges`.
2. `apps/desktop/src/rail/RailRow.tsx`, `isContainer`: the Workstream row that draws no Changes icon today; `apps/desktop/src/changes/WorktreeControl.tsx`: `leader.changes` on `agent` rows only.
3. `scenarios/ui-rail-fixed-marks.md`, U7590a and U7590d; `scenarios/ui-rail-row-columns.md`, RRT4: the row's places and marks.
4. `scenarios/ui-changes-remote-main.md`, U7955a: the calls through `group` that the record's view does not make.
