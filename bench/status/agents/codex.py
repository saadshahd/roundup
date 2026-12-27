"""How to run Codex against the pretend model, and what its dialogs look like."""

import json
import re
from pathlib import Path

ROUNDUP_ENGINE = "codex"
ROUNDUP_BIN = "CODEX"
HERDR_KIND = "codex"
COMMAND = "codex"
MAIN_TOOLS = 4

READY = re.compile(r"^\s*›(?!\s*\d\.)", re.M)
DIALOGS = {
    "trust": re.compile(r"Do you trust|Trust this (folder|directory)"),
    "permission": re.compile(r"Would you like to (run|make|grant)"),
    "question": re.compile(r"^\s*\? \S", re.M),
    "plan": re.compile(r"Implement this plan\?"),
}
# The permission dialog for one named command, for when the dialog before it may still be on the screen.
ASKS_FOR = r"Would you like to run[\s\S]*{}\s"
# Dialogs about an app's own hooks, which the person passes before the session starts.
OPENING = [
    (re.compile(r"› 1\. Review hooks"), b"2"),
    (re.compile(r"› 2\. Trust all and continue"), b"\r"),
]
ASKS_FOR = r"\$ [^\n]*{}\s"
KEYS = {
    "trust": b"\r",
    "allow": b"y",
    "answer": (b"timer", b"\r"),
    "approve": b"\r",
    "deny": b"\x1b",
    "allow subagent": b"y",
    "deny subagent": b"3",
    "reject": b"3",
    "dismiss": (b"\x1b[1;2D", b"\x1d"),
    "clear": (b"/clear", b"\r"),
    "stop": b"\x1b",
    "plan mode": (b"/plan", b"\r"),
}
# Esc also drops every dialog behind the open one and leaves its command waiting unseen; 3 refuses this one alone.
SUBAGENT_BANNER = re.compile(r"Thread: /root/")
REFUSED_SUBAGENT_ENDS = True
# Codex starts no turn of its own when background work ends.
WAKES = False
CANNOT = {
    "background-command": "Codex starts no turn when a background command ends, so no report follows",
    "background-command-reopen": "Codex starts no turn when a background command ends, so no report follows",
    "background-then-question": "Codex starts no turn when a background command ends, so no question follows",
    **dict.fromkeys(
        ("subagent-asks-agent-ends", "subagent-background", "subagent-refused", "subagents-both-ask"),
        "Codex starts no turn when a subagent ends after the main agent's turn, so no report follows"),
}


def install(home: Path, cwd: Path, url: str, trusted=True) -> dict:
    config = home / ".codex"
    config.mkdir(parents=True, exist_ok=True)
    trust = f'[projects."{cwd}"]\ntrust_level = "trusted"\n' if trusted else ""
    # The bench plays under /tmp, which Codex lets every command write unless told otherwise.
    (config / "config.toml").write_text(f"""
model_provider = "bench"
approval_policy = "on-request"
sandbox_mode = "workspace-write"
check_for_update_on_startup = false
[sandbox_workspace_write]
exclude_slash_tmp = true
exclude_tmpdir_env_var = true
[model_providers.bench]
name = "bench"
base_url = "{url}/v1"
wire_api = "responses"
supports_websockets = false
[analytics]
enabled = false
{trust}""")
    return {}


def script(call: str) -> dict:
    """Codex's model reaches the shell and the editor through one tool that runs JavaScript."""
    return {"namespace": "functions", "name": "exec", "input": f"text(await tools.{call});"}


def tool(step: dict) -> dict:
    """`after` holds what the model does after a tool that returns at once, inside the same reply."""
    kind = step["tool"]
    asks = step.get("dialog") == "permission"
    if kind == "shell":
        command = f"sleep {step.get('seconds', 0)}"
        made = {"cmd": command, "yield_time_ms": 1000 if step.get("background") else 30000}
        if asks:
            made |= {
                "cmd": f"{command} && touch bench-{step.get('name', 'file')}",
                "sandbox_permissions": "require_escalated",
                "justification": "Do you want to run this step?",
            }
        return script(f"exec_command({json.dumps(made)})")
    if kind == "edit":
        # Codex asks only for a file outside the project.
        path = "../notes.md" if asks else "notes.md"
        patch = f"*** Begin Patch\n*** Add File: {path}\n+one line\n*** End Patch"
        return script(f"apply_patch({json.dumps(patch)})")
    if kind == "question":
        asked = {"questions": [{"title": step["question"], "options": step["options"]}]}
        # The question does not hold Codex up: it may work on beside it.
        after = {"text": "Waiting for your choice."}
        if "works" in step:
            after = {"tools": [tool({"tool": "shell", "seconds": step["works"]})]}
        return {"namespace": "functions", "name": "request_user_input_async",
                "arguments": json.dumps(asked), "after": after}
    if kind == "subagent":
        # Codex takes only small letters, digits and underscores here; model.mjs reads the name back.
        order = {"task_name": step["conversation"].lower().replace("-", "_"), "message": step["conversation"], "fork_turns": "none"}
        wait = {"namespace": "collaboration", "name": "wait_agent",
                "arguments": json.dumps({"timeout_ms": 600000})}
        spawn = {"namespace": "collaboration", "name": "spawn_agent", "arguments": json.dumps(order)}
        return spawn | ({"after": {"tools": [wait]}} if step.get("waits") else {})
    if kind == "follow-up":
        order = {"target": step["conversation"].lower().replace("-", "_"), "message": step["conversation"]}
        return {"namespace": "collaboration", "name": "followup_task", "arguments": json.dumps(order)}
    raise ValueError(f"Codex has no tool for {kind!r}")


def plan(text: str) -> dict:
    return {"text": f"<proposed_plan>\n{text}\n</proposed_plan>"}
