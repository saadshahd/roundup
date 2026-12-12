"""Replays a recorded run of a vendor TUI's OSC 7501 reports (`crates/agents/src/*/recorded/`).

The file is a JSON list: `{"osc": "7501;…"}` writes that report as `ESC ] … BEL`, and
`{"wait": true}` blocks until one byte arrives on stdin, standing for the user's answer.
"""
import json
import os
import sys


def replay(path):
    with open(path) as file:
        events = json.load(file)
    for entry in events:
        if "osc" in entry:
            sys.stdout.write(f"\x1b]{entry['osc']}\x07")
            sys.stdout.flush()
        elif entry.get("wait"):
            os.read(0, 1)
