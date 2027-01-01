#!/usr/bin/env python3
"""Stands in for `codex` in the end-to-end tests.

It does only what the Codex TUI does that roundup can see: it is started with `--cd <dir>`, `-c`
overrides and an optional prompt positional. Any other flag is a usage error, as a Codex release
that lacks it gives (CA6): it exits 2 before logging the start.

  FAKE_CODEX_LAUNCH_LOG a file path (CA2): each start appends one JSON line {"argv", "env"}: the
                        arguments it was started with, and the CODEX_HOME, ROUNDUP_AGENT_ID and
                        PATH it saw
  FAKE_CODEX_REPLAY a recorded run (`crates/agents/src/codex/recorded/*.json`): replays its OSC 7501 reports
                    through `osc_replay`, waiting on stdin where the file says the user answers

It then sleeps until the Daemon stops it.
"""
import json
import os
import sys
import time

from osc_replay import replay
from slow_tui import read_late


def unknown_flag(argv):
    rest = list(argv)
    while rest:
        arg = rest.pop(0)
        if arg in ("--cd", "-c") and rest:
            rest.pop(0)
        elif arg == "--":
            return None if len(rest) <= 1 else rest[1]
        elif arg.startswith("-"):
            return arg
        elif rest:
            return rest[0]
    return None


if sys.argv[1:2] == ["app-server"]:
    sys.exit(1)

if sys.argv[1:3] == ["login", "status"]:
    sys.exit(0)

flag = unknown_flag(sys.argv[1:])
if flag is not None:
    sys.stderr.write(f"error: unexpected argument '{flag}' found\n")
    sys.exit(2)

log = os.environ.get("FAKE_CODEX_LAUNCH_LOG")
if log:
    names = ("CODEX_HOME", "ROUNDUP_AGENT_ID", "ROUNDUP_ATTEMPT", "PATH")
    with open(log, "a") as out:
        out.write(
            json.dumps(
                {
                    "argv": sys.argv[1:],
                    "env": {name: os.environ.get(name) for name in names},
                }
            )
            + "\n"
        )

read_late(os.environ.get("FAKE_CODEX_REPLAY"))
# the real TUI turns bracketed paste on once it reads input
print("\x1b[?2004h", end="", flush=True)
replay_path = os.environ.get("FAKE_CODEX_REPLAY")
if replay_path:
    replay(replay_path)

time.sleep(3600)
