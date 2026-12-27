"""How to run OpenCode 1.x against the pretend model, and what its dialogs look like."""

import json
import re
from pathlib import Path

ROUNDUP_ENGINE = "opencode"
ROUNDUP_BIN = "OPENCODE"
HERDR_KIND = "opencode"
COMMAND = "opencode"
MAIN_TOOLS = 3
FOREGROUND = "OpenCode 1.x runs every subagent in the foreground"
CANNOT = {
    "plan-approve": "OpenCode's plan agent ends its turn with the plan; no dialog approves it",
    "permission-keys": "an arrow or letter in OpenCode's permission dialog moves off the button that allows",
    "trust-folder": "OpenCode never asks whether a folder is trusted",
    "background-command": "OpenCode 1.x runs every command in the foreground",
    "background-command-reopen": "OpenCode 1.x runs every command in the foreground",
    "background-then-question": "OpenCode 1.x runs every command in the foreground",
    "question-over-background": "OpenCode 1.x runs every command in the foreground",
    "subagent-background": FOREGROUND,
    "agent-and-subagent-ask": FOREGROUND,
    "agent-and-subagent-refused": FOREGROUND,
    "subagent-asks-agent-ends": FOREGROUND,
    "subagent-refused": FOREGROUND,
    "subagent-silent": FOREGROUND,
    "subagents-both-ask": FOREGROUND,
}

READY = re.compile(r"Ask anything")
DIALOGS = {
    "permission": re.compile(r"Permission required"),
    "question": re.compile(r"enter submit|↑↓ select"),
}
# The permission dialog for one named command, for when the dialog before it may still be on the screen.
ASKS_FOR = r"Permission required[\s\S]*{}\s"
RIGHT = b"\x1b[C"
KEYS = {
    "allow": b"\r",
    "answer": b"\r",
    "deny": b"\x1b",
    "reject": (RIGHT, RIGHT, b"\r"),
    "stop": (b"\x1b", b"\x1b"),
}


def install(home: Path, cwd: Path, url: str, trusted=True) -> dict:
    config = home / ".config/opencode"
    config.mkdir(parents=True, exist_ok=True)
    model = {"name": "Bench", "tool_call": True, "limit": {"context": 200000, "output": 8000}}
    (config / "opencode.json").write_text(json.dumps({
        "$schema": "https://opencode.ai/config.json",
        "provider": {
            "bench": {
                "npm": "@ai-sdk/openai-compatible",
                "name": "Bench",
                "options": {"baseURL": f"{url}/v1", "apiKey": "mock"},
                "models": {"bench": model},
            },
        },
        "model": "bench/bench",
        "small_model": "bench/bench",
        "autoupdate": False,
        "share": "disabled",
        # OpenCode asks for nothing by default, so only the steps that ask match a rule that asks.
        "permission": {"bash": {"*": "allow", "*touch*": "ask"}, "edit": "ask"},
    }))
    # OpenCode 1.x downloads its plugin kit into this folder on its first start and waits for it;
    # a folder that already lists the kit is left alone, as on any later start.
    kit = {"dependencies": {"@opencode-ai/plugin": "*"}}
    (config / "node_modules").mkdir()
    (config / "package.json").write_text(json.dumps(kit))
    (config / "package-lock.json").write_text(json.dumps({"lockfileVersion": 3, "packages": {"": kit}}))
    return {
        "OPENCODE_DISABLE_MODELS_FETCH": "1",
        "OPENCODE_DISABLE_AUTOUPDATE": "1",
        "OPENCODE_DISABLE_LSP_DOWNLOAD": "1",
    }


def tool(step: dict) -> dict:
    # OpenCode stops to ask whether to go on after three calls that are the same.
    kind, number = step["tool"], step.get("number", 1)
    if kind == "shell":
        asks = step.get("dialog") == "permission"
        command = f"sleep {step.get('seconds', 0)}"
        command = f"{command} && touch bench-{step.get('name', 'file')}" if asks else command
        return {"name": "bash", "arguments": json.dumps({"command": command, "description": f"Run step {number}"})}
    if kind == "edit":
        return {"name": "write", "arguments": json.dumps({"filePath": "notes.md", "content": f"line {number}\n"})}
    if kind == "read":
        # A file outside the project asks.
        return {"name": "read", "arguments": json.dumps({"filePath": step["path"]})}
    if kind == "question":
        question = {
            "question": step["question"],
            "header": "Choice",
            "options": [{"label": o, "description": o} for o in step["options"]],
        }
        return {"name": "question", "arguments": json.dumps({"questions": [question]})}
    if kind == "subagent":
        made = {"description": "Look into it", "prompt": step["conversation"], "subagent_type": "general"}
        return {"name": "task", "arguments": json.dumps(made)}
    raise ValueError(f"OpenCode has no tool for {kind!r}")
