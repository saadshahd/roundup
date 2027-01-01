#!/usr/bin/env python3
"""Stands in for `opencode` in the end-to-end tests.

It does only what the OpenCode TUI does that roundup can see: it is started with its project as
the positional, an optional `--prompt`, and an `OPENCODE_CONFIG_CONTENT` of inline JSON.

  FAKE_OPENCODE_LAUNCH_LOG a file path (OA2): each start appends one JSON line {"argv", "env", "config"}: the
                           arguments it was started with, the OPENCODE_CONFIG_DIR (never set), ROUNDUP_AGENT_ID and
                           PATH it saw, and the OPENCODE_CONFIG_CONTENT it parsed
  FAKE_OPENCODE_REPLAY a recorded run (`crates/agents/src/opencode/recorded/*.json`): replays its OSC 7501 reports
                       through `osc_replay`, waiting on stdin where the file says the user answers

It then sleeps until the Daemon stops it.
"""
import json
import os
import sys
import time

from osc_replay import replay
from slow_tui import read_late

if sys.argv[1:2] == ["--version"]:
    print("2.5.1")
    sys.exit(0)

if sys.argv[1:2] == ["models"]:
    sys.exit(0)

log = os.environ.get("FAKE_OPENCODE_LAUNCH_LOG")
if log:
    try:
        config = json.loads(os.environ.get("OPENCODE_CONFIG_CONTENT", ""))
    except ValueError:
        config = None
    names = ("OPENCODE_CONFIG_DIR", "ROUNDUP_AGENT_ID", "PATH")
    with open(log, "a") as out:
        out.write(
            json.dumps(
                {
                    "argv": sys.argv[1:],
                    "env": {name: os.environ.get(name) for name in names},
                    "config": config,
                }
            )
            + "\n"
        )

read_late(os.environ.get("FAKE_OPENCODE_REPLAY"))
# the real TUI turns bracketed paste on once it reads input
print("\x1b[?2004h", end="", flush=True)
replay_path = os.environ.get("FAKE_OPENCODE_REPLAY")
if replay_path:
    replay(replay_path)

time.sleep(3600)
