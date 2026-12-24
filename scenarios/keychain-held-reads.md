# A locked login keychain holds the Daemon's own `gh` reads and raises no password window (KC12244a to KC12244f)

Module: `crates/rupd` (`src/github.rs`), `crates/agents` (`src/github_fold.rs`, `src/pr_checks.rs`), `apps/desktop/src-tauri` (`src/facts.rs`) and `scenarios/` only for this specification. Ids: KC12244a, KC12244b, KC12244c, KC12244d, KC12244e, KC12244f. Work order: [#12244](https://github.com/saadshahd/roundup/issues/12244). Terms: Daemon, Project (`GLOSSARY.md`). Rule 7 holds.

While the Mac's login keychain is locked, each `gh` the Daemon starts by itself runs `security find-generic-password -s gh:github.com` and macOS raises "security wants to use the “login” keychain" again after every Cancel. Claude Code's own reads, storing the password, unlocking the keychain and how `gh` signs in are out of scope.

**KC12244a a Daemon-started `gh` waits while the keychain is locked.** Given macOS, a Daemon-started `gh` call (a timer, a poll or an event: the reads of `github.rs`, `github_fold.rs` and `pr_checks.rs`) and the login keychain locked, then the call starts no `gh` and returns as held. Every such call goes through one shared function in `crates/agents` that `github.rs`, `github_fold.rs` and `pr_checks.rs` all call, so no spawn site skips it (policy). Unlocked, the call runs `gh` as before. Tests: `kc12244a_locked_starts_no_gh`, `kc12244a_unlocked_runs_gh`, with a stand-in lock state and a fake `gh` that records its starts.

**KC12244b the lock check raises no window.** Given macOS, when the Daemon reads the lock state, then it calls `SecKeychainGetStatus` on the default keychain (locked when `kSecUnlockStateStatus` is clear) and never runs `security show-keychain-info`, `security find-generic-password` or any `gh`. A failed or unreadable status counts as unlocked, so a Mac without the check behaves as before. Off macOS the state is always unlocked. The macOS call runs on the `macos-latest` job of `check`; Linux tests use the stand-in. Test: `kc12244b_an_unreadable_status_is_unlocked`.

**KC12244c held reads run again within 10 seconds of the unlock.** Given held reads and the keychain then unlocked, when the Daemon next looks, then each held read runs within 10 s, with no restart. While held, the Daemon looks at most once per second and starts no `gh`. Tests: `kc12244c_unlock_releases_held_reads_within_10s` (stand-in state flipped to unlocked, paused clock), `kc12244c_a_held_read_polls_no_gh_while_locked`. The App's own `gh auth status` at start is held the same way: meanwhile the sign-in reads as not known yet, never as signed out, and it is read again after the unlock. Test: `kc12244c_the_app_start_read_is_paused_and_runs_after_the_unlock`.

**KC12244d a user's own call and a `gh` without keychain use are not held.** Given a call the user starts (open a PR, send feedback), then it runs `gh` with the keychain locked, so macOS may ask once. Given `GH_TOKEN` or `GITHUB_TOKEN` set in the Daemon's environment, or `gh`'s plain `hosts.yml` holding an `oauth_token` for `github.com`, then a Daemon-started call is not held either. Tests: `kc12244d_a_user_call_runs_while_locked`, `kc12244d_token_in_the_environment_is_not_held`, `kc12244d_a_plain_hosts_file_token_is_not_held`.

**KC12244e a held read is no error.** Given a held read, then it raises no error and changes nothing the Daemon holds, so the last read stays on screen, and the log gets one line when the keychain locks and none for each held call. Tests: `kc12244e_a_held_read_keeps_the_last_state`, `kc12244e_one_log_line_per_lock`.

**KC12244f the owner sees no window on the Mac (observer).** Given the build after KC12244a to KC12244e on the owner's Mac, when the login keychain is locked for 10 min with Projects open, then no "login keychain" window is raised by `gh` calls the Daemon starts, and a minute after the unlock the PR checks read again. Observer: the user on the Mac (L46); policy.

**Regression.** A5168a to A5168d, the conditional check reads of `pr_checks.rs` and idle-poll cost (`scenarios/idle-polls.md`) keep every clause.

## Verification

| Command | Pass | Failure row, one per failure |
|---|---|---|
| `cargo nextest run -p agents -p rupd -p desktop -E 'test(kc12244)'` | exit 0, the tests named above selected | command, exit code, failed test or missing selection |
| `loop/rules.sh scenario-ids` | exit 0 | command, exit code, duplicate heading |
| `loop/rules.sh vocab` | exit 0 | command, exit code, offending name |
