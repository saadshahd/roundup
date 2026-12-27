"""How to run agy against the pretend model, and what its dialogs look like."""

import json
import re
from pathlib import Path

ROUNDUP_ENGINE = "agy"
ROUNDUP_BIN = "AGY"
HERDR_KIND = "agy"
HERDR_INTEGRATION = "antigravity-cli"
COMMAND = "agy"
MAIN_TOOLS = 3
# aimock ends a Gemini tool call with FUNCTION_CALL; the real API says STOP, and agy drops anything else.
TOOL_FINISH = "STOP"
CANNOT = {
    "plan-approve": "agy's command line has no button that approves a plan; the person replies in words",
    "subagent-refused": "agy ends a subagent whose command the person refuses, so it never works on",
    "subagent-permission": "agy runs every subagent in the background, as subagent-background plays",
}

READY = re.compile(r"\? for shortcuts")
DIALOGS = {
    "trust": re.compile(r"Do you trust the contents"),
    "permission": re.compile(r"Requesting permission for|Allow creation of|needs approval for|Approval Required"),
    "question": re.compile(r"Question 1/1"),
}
# The permission dialog for one named command, for when the dialog before it may still be on the screen.
ASKS_FOR = r"Requesting permission for[\s\S]*{}\s"
# A waiting subagent shows only a line, with its own keys, unless the main agent's dialog is open.
SUBAGENT_BANNER = re.compile(r"^(?![\s\S]*Requesting permission for)[\s\S]*(needs approval for|Approval Required)")
# The main agent's dialog covers that line, so a person refuses the subagent in its own view, opened before.
REFUSED_SUBAGENT_ENDS = True
SUBAGENT_VIEW = (re.compile(r"alt\+j manage"), b"\x1bj")
KEYS = {
    "trust": b"\r",
    "allow": b"\r",
    "allow subagent": b"\x0b",
    "answer": b"\r",
    "deny": b"\x1b",
    "deny subagent": (b"\x1b[B", b"\r", b"\x1b"),
    "reject": b"4",
    "stop": b"\x1b",
}


def install(home: Path, cwd: Path, url: str, trusted=True) -> dict:
    config = home / ".gemini/antigravity-cli"
    config.mkdir(parents=True, exist_ok=True)
    (home / ".gemini/config").mkdir()
    (config / "settings.json").write_text(json.dumps({
        "modelProvider": "gemini", "trustedWorkspaces": [str(cwd)] if trusted else [],
        "agentMode": "",
        "permissions": {"allow": ["command(sleep)"], "ask": ["write_file(*)"]},
    }))
    # What agy keeps once a person has closed its first-start pages, data sharing left unticked.
    (config / "cache").mkdir()
    (config / "cache/onboarding.json").write_text(json.dumps({
        "consumerOnboardingComplete": True, "onboardingComplete": True,
    }))
    return {
        "GEMINI_API_KEY": "mock",
        "GOOGLE_GEMINI_BASE_URL": url,
        "AGY_CLI_DISABLE_AUTO_UPDATE": "true",
    }


def tool(step: dict) -> dict:
    kind = step["tool"]
    if kind == "shell":
        asks = step.get("dialog") == "permission"
        seconds = step.get("seconds", 0)
        # agy moves a command to the background after 10 s, whatever the model asked for.
        command = f"sleep {seconds if step.get('background') else min(seconds, 8)}"
        command = f"{command} && touch bench-{step.get('name', 'file')}" if asks else command
        wait = 500 if step.get("background") else 10000
        made = {"CommandLine": command, "toolSummary": "Run a step", "WaitMsBeforeAsync": wait}
        return {"name": "run_command", "arguments": json.dumps(made)}
    if kind == "edit":
        made = {"Path": "{cwd}/notes.md", "Content": "one line\n"}
        return {"name": "write_file", "arguments": json.dumps(made)}
    if kind == "question":
        question = {"question": step["question"], "options": step["options"]}
        return {"name": "ask_question", "arguments": json.dumps({"questions": [question]})}
    if kind == "subagent":
        made = {"TypeName": "self", "Role": "File helper", "Prompt": step["conversation"]}
        return {"name": "invoke_subagent", "arguments": json.dumps(made)}
    raise ValueError(f"agy has no tool for {kind!r}")
