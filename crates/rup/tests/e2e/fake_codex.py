#!/usr/bin/env python3
"""Stands in for `codex` in the end-to-end tests.

It does only what the Codex TUI does that roundup can see: it is started with `--cd <dir>`, `-c`
overrides and an optional prompt positional.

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

replay_path = os.environ.get("FAKE_CODEX_REPLAY")
if replay_path:
    replay(replay_path)

time.sleep(3600)
