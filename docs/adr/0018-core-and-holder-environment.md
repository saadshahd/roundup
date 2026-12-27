# A core and its programs start from an explicit environment

Status: Accepted. Amended by ADR 0041: each new Terminal gets a session of its own.

## Decision

The Daemon starts herdr-core with `env -i` and only the variables it names, and connects it to roundup's own session (`roundup`), apart from Herdr.app's. Each program a Terminal starts runs under a `sh` that unsets every `CLAUDE_CONFIG_DIR`, `ROUNDUP_*` and `FAKE_CLAUDE_*` variable the holder carries and the launch did not name, then `exec`s the argv. Only the App's values reach the program.

## Considered

- Passing the Daemon's own environment through: not adopted. A holder's variables would decide a program's.
- Clearing a variable by setting it to an empty string: not adopted. An empty value still sets the variable.

## Why

A program's environment must come from the launch alone. A leftover variable from a long-lived core or a test would change which config or session a program uses.

## Notes

Scenarios: MC16, MC51, MC60. A test-support core also gets a fresh `HOME`, a session other than `roundup`, and a socket folder under `/tmp`, because the socket path must fit the 104 bytes macOS allows. The core's `terminal.wait` answers `exit_code: null` right after an exit, so the Daemon reads `terminal.get` after a settle delay (X8). The code carries no pointer to this record.
