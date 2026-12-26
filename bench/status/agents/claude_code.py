"""How to run Claude Code against the pretend model, and what its dialogs look like."""

import json
import re
from pathlib import Path

ROUNDUP_ENGINE = "claude-code"
ROUNDUP_BIN = "CLAUDE"
HERDR_KIND = "claude"
COMMAND = "claude"
MAIN_TOOLS = 4
KEY = "sk-mock-key-000000000000000000000001"

READY = re.compile(r"^\s*(>|❯)", re.M)
DIALOGS = {
    "trust": re.compile(r"Trust this folder\?"),
    "permission": re.compile(r"Do you want to (proceed|make this edit|create|overwrite)|1\. Yes"),
    "question": re.compile(r"Enter to select|Type something"),
    "plan": re.compile(r"Exit plan mode\?"),
}
# The permission dialog for one named command, for when the dialog before it may still be on the screen.
ASKS_FOR = r"{}\s[\s\S]*1\. Yes"
KEYS = {
    "trust": (b"\x1b[B", b"\r"),
    "allow": b"1",
    "answer": b"1",
    "approve": b"1",
    "deny": b"\x1b",
    "reject": b"4",
    "stop": b"\x1b",
    "plan mode": (b"\x1b[Z", b"\x1b[Z"),
}


def install(home: Path, cwd: Path, url: str, trusted=True) -> dict:
    config = home / ".claude"
    config.mkdir(parents=True, exist_ok=True)
    (config / "settings.json").write_text(json.dumps(
        {"apiKeyHelper": f"printf {KEY}", "permissions": {"defaultMode": "default"}}))
    state = {
        "hasCompletedOnboarding": True,
        "theme": "dark",
        "lastOnboardingVersion": "9.9.9",
        "lastReleaseNotesSeen": "9.9.9",
        "customApiKeyResponses": {"approved": [KEY[-20:]], "rejected": []},
        "hasSeenAutoDefaultNudge": True,
        "hasResetAutoModeOptInForDefaultOffer": True,
        "hasSeenAutoModeEntryWarning": True,
        "projects": {str(cwd): {"hasTrustDialogAccepted": trusted}},
    }
    for place in (home / ".claude.json", config / ".claude.json"):
        place.write_text(json.dumps(state))
    # Without this the project would open in auto mode, where nothing asks.
    (cwd / ".claude").mkdir()
    (cwd / ".claude/settings.json").write_text(
        json.dumps({"permissions": {"defaultMode": "default"}}))
    return {
        "ANTHROPIC_BASE_URL": url,
        "CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC": "1",
        "DISABLE_AUTOUPDATER": "1",
        "CLAUDE_CODE_DISABLE_OFFICIAL_MARKETPLACE_AUTOINSTALL": "1",
    }


def tool(step: dict) -> dict:
    kind = step["tool"]
    if kind == "shell":
        asks = step.get("dialog") == "permission"
        # A read-only command runs unasked; writing a file outside the read-only list asks.
        command = f"sleep {step.get('seconds', 0)}"
        command = f"{command} && touch bench-{step.get('name', 'file')}" if asks else command
        made = {"command": command, "description": "Run a step"}
        if step.get("background"):
            made["run_in_background"] = True
        return {"name": "Bash", "arguments": json.dumps(made)}
    if kind == "read":
        # A file outside the project asks; reads in one reply run side by side.
        return {"name": "Read", "arguments": json.dumps({"file_path": step["path"]})}
    if kind == "edit":
        return {"name": "Write", "arguments": json.dumps({"file_path": "notes.md", "content": "one line\n"})}
    if kind == "question":
        question = {
            "question": step["question"],
            "header": "Choice",
            "multiSelect": False,
            "options": [{"label": o, "description": o} for o in step["options"]],
        }
        return {"name": "AskUserQuestion", "arguments": json.dumps({"questions": [question]})}
    if kind == "subagent":
        made = {
            "description": "Look into it",
            "prompt": step["conversation"],
            "subagent_type": "general-purpose",
        }
        if step.get("background"):
            made["run_in_background"] = True
        return {"name": "Agent", "arguments": json.dumps(made)}
    raise ValueError(f"Claude Code has no tool for {kind!r}")


def plan(text: str) -> dict:
    # With no plan file written, the dialog shows the plan from the reply.
    return {"text": text, "tools": [{"name": "ExitPlanMode", "arguments": "{}"}]}
