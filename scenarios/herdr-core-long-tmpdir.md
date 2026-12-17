# `herdr-core` starts under a long `TMPDIR` (LT10494)

Module: `crates/terminal` (`src/host.rs`) and `scenarios/` only for this specification. Ids: LT10494a–LT10494b. Work order: [#10494](https://github.com/saadshahd/roundup/issues/10494). Terms: Terminal, herdr-core (`GLOSSARY.md`). Rule 7 holds.

`core_vars` forwards the caller's `TMPDIR` into the `env -i` of `herdr-core`, which binds its Unix socket under it. Under macOS's long `TMPDIR` (`/var/folders/br/…/T/`) the socket path passes the 103-byte `sun_path` limit, the core exits before `hello` and the Terminal fails with `core_closed`.

**LT10494a the core's `TMPDIR` keeps the socket path within `sun_path`.** Given a caller whose `TMPDIR` is longer than 60 bytes, when `core_vars` builds the core's environment, then its `TMPDIR` is a directory whose length plus the socket's relative name stays at most 103 bytes, and it exists and is private to the user (policy for the directory choice: a short path under `/tmp`). Given a `TMPDIR` already short enough, then it is forwarded unchanged. Test: `lt10494a_long_tmpdir_is_replaced_by_a_short_private_one` and `lt10494a_short_tmpdir_is_forwarded` in `crates/terminal/src/host.rs`, each reading `core_vars`.

**LT10494b a Terminal opens under a long `TMPDIR`.** Given the Daemon started with a `TMPDIR` of 120 bytes, when a Terminal opens, then `herdr-core` answers `hello` and no `core_closed` error is raised. Test: `lt10494b_terminal_opens_under_a_long_tmpdir` in `crates/terminal/tests/`, on the `herdr-core` the other terminal tests use.

## Verification

| Command | Pass | Failure row, one per failure |
|---|---|---|
| `cargo nextest run -p terminal -E 'test(lt10494)'` | exit 0, LT10494a's two tests and LT10494b's test selected | command, exit code, failed test or missing selection |
| `loop/rules.sh scenario-ids` | exit 0 | command, exit code, duplicate heading |
| `loop/rules.sh vocab` | exit 0 | command, exit code, offending name |
