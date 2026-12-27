"""How to run OpenCode 2.x against the pretend model; what it shares with 1.x is in opencode.py."""

import json
import re
import socket
import subprocess
from pathlib import Path

from agents.opencode import (  # noqa: F401
    ASKS_FOR, COMMAND, DIALOGS, HERDR_KIND, KEYS, MAIN_TOOLS, READY, ROUNDUP_BIN, ROUNDUP_ENGINE,
)
from agents.opencode import CANNOT as CANNOT_1X
from agents.opencode import install as install_1x
from agents.opencode import tool as tool_1x

CANNOT = {name: CANNOT_1X[name] for name in ("plan-approve", "trust-folder", "permission-keys")} | {
    "subagent-permission": "OpenCode 2.x runs every subagent in the background; subagent-background plays it",
    "permission-side-by-side": "OpenCode 2.x reads a file outside the project without asking",
}

# Refusing a subagent's command opens a form that asks what to do instead.
REFUSAL_FORM = re.compile(r"Tell OpenCode what to do differently")


def install(home: Path, cwd: Path, url: str, trusted=True) -> dict:
    env = install_1x(home, cwd, url)
    # Outside roundup the program shares one service on a fixed port; runs side by side need their own.
    with socket.socket() as free:
        free.bind(("127.0.0.1", 0))
        port = free.getsockname()[1]
    (home / ".config/opencode/service.json").write_text(json.dumps({"port": port}))
    return env


def first_start(program: Path, home: Path, cwd: Path, env: dict):
    """Two copies that start at once on a new HOME both create the database, and one of them ends."""
    env = env | {"HOME": str(home)}
    for command in (["models"], ["service", "stop"]):
        subprocess.run([program, *command], cwd=cwd, env=env, check=True, capture_output=True, timeout=60)


def tool(step: dict) -> dict:
    made = tool_1x(step)
    given = json.loads(made["arguments"])
    if made["name"] == "bash":
        kept = {"command": given["command"]} | ({"background": True} if step.get("background") else {})
        return {"name": "shell", "arguments": json.dumps(kept)}
    if made["name"] == "write":
        return {"name": "write", "arguments": json.dumps({"path": given["filePath"], "content": given["content"]})}
    if made["name"] == "task":
        given["agent"] = given.pop("subagent_type")
        return {"name": "subagent", "arguments": json.dumps(given)}
    return made
