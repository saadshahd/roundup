# roundup's own fetch never makes another fetch fail on a ref lock

Module: `crates/agents` (the `Git` runner, `worktree/fresh.rs`, `worktree/remote_main.rs`); RL13238.

Acceptance for [#13238](https://github.com/saadshahd/roundup/issues/13238). While roundup's own fetch moved `origin/main`, Fetch in Changes (`agent.fetchRemoteMain`) and a `git fetch` in a Worktree failed with `cannot lock ref 'refs/remotes/origin/main'`, and the App said the remote was unreachable (U7693b). Both succeeded when roundup's fetch was held until they ended. roundup's own fetch lost no data: it logged a warning and left the refs as they were.

**Cause and decision.** `Git::refresh` (run when Worktrees are turned on and when an Agent starts) fetches `+refs/heads/*:refs/remotes/<remote>/*`, so for its whole run `refs/remotes/<remote>/*` is the ref a second fetch of the same repository also writes. Two fetches into one ref lose to whichever locks it first, and git retries a held ref lock for only 100 ms (`core.filesRefLockTimeout`). The specification run decides: no fetch roundup starts holds a ref lock while it waits on the network or writes a pack. The one write it makes to `refs/remotes/<remote>/*` is a single short `git update-ref --stdin` transaction, after the fetch finished, which waits up to 5 s for a lock another git holds (`-c core.filesRefLockTimeout=5000`). That is the whole answer for the `git fetch` roundup does not start: roundup cannot reach the Agent's or the user's own `git`, and it changes no repository config or git wrapper for it; it shortens what its own fetches hold, so git's own 100 ms retry outlasts them. The build run measures that the held time is under 100 ms on the temporary repository of the test; if it cannot hold that, it puts the question on the Issue and does not weaken the clauses.

**RL13238a roundup's fetches hold no ref lock while they download.** Given a repository with an origin and a `git` on the test's `PATH` that sleeps inside `fetch` before it exits, then:
- **One class.** Every fetch roundup starts into a repository's `refs/remotes/<remote>/*` goes through the same path: `Git::refresh`, and the fetches of `plan_moved` and `clone_or_fetch` (`worktree/clone.rs`) and `fetch_remote_main`. The path fetches into `refs/roundup/fetched/<remote>/*` (no lock on a `refs/remotes` ref), then runs one `update-ref --stdin` transaction that moves the `refs/remotes/<remote>/*` refs it fetched, and deletes its `refs/roundup/fetched` refs. A fetch whose update loses the lock after 5 s fails with git's cause, as before, and moves no ref.
- **While it downloads.** Held inside its fetch, `refs/remotes/origin/main.lock` does not exist and a `git fetch origin main` run in a Worktree of the repository in that time succeeds. Asserted in `rl13238a_a_worktree_fetch_succeeds_while_roundups_own_fetch_downloads`.
- **While it updates.** With `refs/remotes/origin/main.lock` held by another git for 1 s, roundup's own update waits for it and then moves the ref, and the fetch succeeds. Asserted in `rl13238a_roundups_own_update_waits_for_a_held_lock_and_then_moves_the_ref`.

**RL13238b Fetch in Changes succeeds while roundup's own fetch runs.** Given `agent.fetchRemoteMain` (U7693b) for an Agent whose repository has a `Git::refresh` in flight, then:
- **Succeeds.** The call answers `FetchedMain` with the count of commits it brought, not `remote_unreachable`, and `origin/<default>` reads the pushed commit afterwards. Asserted in `rl13238b_fetch_remote_main_succeeds_while_a_refresh_is_in_flight`, with the same `git` on `PATH` holding the refresh inside its fetch.
- **Still only main.** The call writes `refs/remotes/origin/<default>` alone, as U7693b says: no other branch, no tag, no config. Asserted by `u7693b_fetch_updates_only_the_remote_main_ref_and_counts_the_commits`, which keeps passing.
- **Real failures.** A remote that fails or does not answer still fails with `remote_unreachable` and git's cause in full, and a ref lock held longer than 5 s fails with that lock's message. Asserted by `u7693b_both_calls_fail_with_their_cause_and_a_failed_fetch_changes_nothing`, which keeps passing, and by `rl13238b_a_lock_held_past_the_wait_fails_with_the_locks_cause`.

**RL13238c two fetches of roundup's own do not race each other.** Given two roundup fetches of the same repository started at once (an Agent starts while Worktrees are being turned on), then both succeed and the refs read the remote's, with no warning logged for a lost ref lock. Asserted in `rl13238c_two_own_fetches_of_one_repository_both_succeed`.

Not wanted: a repo config or git wrapper installed for the user's `git`; a retry loop around a failed Fetch press; any change to what `agent.remoteMain` or `agent.fetchRemoteMain` answers; the fix of `lr8672e_remove_with_an_unlanded_file_saves_it_and_not_what_landed`, which has its own PR.

Checks on main (numbered references, not claims that this specification implements them):

1. `scenarios/ui-changes-remote-moved.md`, U7693b: Fetch fetches the remote's main and nothing else.
2. `crates/agents/src/worktree/fresh.rs`, `refresh`: roundup's fetch of `refs/remotes/<remote>/*`.
3. `crates/agents/src/worktree/remote_main.rs`, `fetch_remote_main` and `network`.
4. `crates/agents/src/worktree/clone.rs`, `plan_moved` and `clone_or_fetch`: the other fetches roundup starts.
