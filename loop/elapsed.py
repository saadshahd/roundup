#!/usr/bin/env python3
"""L23: the clock a Claude Code build or fix run may see, as a PostToolUse hook command. `elapsed.py <limit seconds>` reads the
engine's start (`engines.claude` writes it to `$RUNNER_TEMP/claude/clock`) and prints, at most once per `INTERVAL` seconds, the
hook output that puts "elapsed 600s of 1500s" into the model's context as `additionalContext`, never into a tool result;
otherwise it prints nothing. A clock that cannot be read prints nothing and exits 0: a hook never fails a run."""
import json
import os
import sys
import time
from pathlib import Path

INTERVAL = 300


def notice(limit, home, now):
    """The hook output to print now, or None: nothing before `INTERVAL` seconds passed since the engine started or since the
    last notice, which `home/said` holds. The start is the number in `home/clock`, in seconds since the epoch."""
    started = float((home / 'clock').read_text())
    said = home / 'said'
    last = float(said.read_text()) if said.exists() else started
    if now - last < INTERVAL:
        return None
    said.write_text(str(now))
    return json.dumps(dict(hookSpecificOutput=dict(hookEventName='PostToolUse', additionalContext=f'elapsed {int(now - started)}s of {limit}s')))


def main(args, home=None, now=None):
    try:
        found = notice(int(args[0]), home or Path(os.environ['RUNNER_TEMP']) / 'claude', time.time() if now is None else now)
    except (OSError, ValueError, KeyError, IndexError):
        return 0
    if found:
        print(found)
    return 0


if __name__ == '__main__':
    sys.exit(main(sys.argv[1:]))
