#!/usr/bin/env python3
"""Stands in for `opencode` in the end-to-end tests.

It does only what the OpenCode TUI does that roundup can see: it is started with its project as
the positional, an optional `--prompt`, and an `OPENCODE_CONFIG_CONTENT` of inline JSON.

  FAKE_OPENCODE_LAUNCH_LOG a file path (OA2): each start appends one JSON line {"argv", "env", "config"}: the
                           arguments it was started with, the OPENCODE_CONFIG_DIR (never set), ROUNDUP_AGENT_ID and
                           PATH it saw, and the OPENCODE_CONFIG_CONTENT it parsed

It then sleeps until the Daemon stops it.
"""
import json
import os
import sys
import time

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

time.sleep(3600)
