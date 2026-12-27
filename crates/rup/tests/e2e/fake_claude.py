#!/usr/bin/env python3
"""Stands in for `claude` in the end-to-end tests.

It does only what Claude Code does that roundup can see: it runs the hook command from the
`--settings` file, and talks MCP to the `roundup` server from the `--mcp-config`
file. What it does comes from the environment, so one script serves every scenario:

  FAKE_CLAUDE_BRIEF_REPORT a file path: written with JSON {"brief": the delivered Brief,
                           "tools": the names the server lists}, as
                           the Brief and the real MCP list stand together
  FAKE_CLAUDE_PROMPT_LOG   a file path (A32): each typed prompt is appended as
                           one JSON line {"resume": whether this run has `--resume`, "prompt": the text}
  FAKE_CLAUDE_HOLD_PROMPT  a file path (B40): a `[wake]` note taken from the inbox is logged, then its turn waits until the file
                           exists, as a Daemon that is killed meanwhile never gets the transcript receipt; the Door's own start
                           Message, which reaches the inbox or the Terminal by how soon the Channel is found, is never held
  FAKE_CLAUDE_HOLD_FIRST_TURN
                           a file path (B56): a prompt starting `held:`, typed or taken from the inbox, is not taken until the file exists, so the
                           Agent idles after SessionStart with its first turn not begun
  FAKE_CLAUDE_CHILD_PROCESS / FAKE_CLAUDE_DOOR_PROCESS
                           JSON argv (H21): started as a child of this process, with the environment of the `--settings`
                           file added, by a run whose settings do not / do allow `mcp__roundup__agent_spawn` (a Door); a process below `claude`
  FAKE_CLAUDE_NO_TRANSCRIPT  set: SessionStart saves no transcript, as for a session Claude Code ends before its first prompt
  FAKE_CLAUDE_HELD_START   a file path (A32): created when HOLD_START blocks before SessionStart
  FAKE_CLAUDE_GROUP_NAMES  JSON list (HU151): the answer to a group's one-shot name call; unset, the call exits 1
  FAKE_CLAUDE_ONE_SHOT_LOG a file path (HU151): each group name call appends its input
  FAKE_CLAUDE_LAUNCH_LOG   a file path (A36, A37): each start appends one JSON line {"argv", "env"}: the arguments it was
                           started with and the ANTHROPIC_MODEL and CLAUDE_CODE_EFFORT_LEVEL it saw. The run then plays
                           SessionStart (naming the conversation `--resume` gave, else a fixed one), idles, and appends
                           each line typed into the Terminal to FAKE_CLAUDE_INPUT_LOG, when that is set
  FAKE_CLAUDE_RUN          JSON list (F2, F4): each item is run with the `env` of the `--settings` file added
                           to the environment, as Claude Code does; a string by `sh -c`, a list directly
  FAKE_CLAUDE_RUN_REPORT   a file path: written with JSON [{"code", "stdout", "stderr"}] for each run
  FAKE_CLAUDE_STRAY        a script path (F5): started as `sh <path>`, a child of this process
  FAKE_CLAUDE_TOOL_SHELL   a file path prefix (AW1): once `<path>-<ROUNDUP_AGENT>` exists, a tool shell `sleep 60` starts below this
                           process, as Claude Code runs one, and `<path>-<ROUNDUP_AGENT>.started` is written once it runs
  FAKE_CLAUDE_MCP_STRAY    a script path (F5): a fake MCP server is started as a child of this process and
                           told to call a tool, which starts `sh <path>` under it

It then sleeps until the Daemon stops it.
"""
import json
import os
import re
import socket
import subprocess
import sys
import threading
import time
import uuid


if sys.argv[1:2] == ["--version"]:
    print("2.1.300 (Claude Code)")
    sys.exit(0)


if sys.argv[1:3] == ["auth", "status"]:
    print(json.dumps({"loggedIn": True}))
    sys.exit(0)


if sys.argv[1:3] == ["plugin", "test"]:
    print("Q11 runtime hook closure: 1 pass")
    sys.exit(0)


if sys.argv[1:3] == ["-p", "/usage"]:
    if os.environ.get("FAKE_CLAUDE_USAGE_LOG"):
        with open(os.environ["FAKE_CLAUDE_USAGE_LOG"], "a") as log:
            log.write(" ".join(sys.argv[1:]) + "\n")
    print(json.dumps({"type": "result", "is_error": False, "result": "Current week (all models): 10% used \u00b7 resets Dec 23 at 4pm (Europe/London)"}))
    sys.exit(0)


if sys.argv[1:2] == ["-p"] and "--json-schema" in sys.argv and "names" in json.loads(sys.argv[sys.argv.index("--json-schema") + 1]).get("properties", {}):
    if os.environ.get("FAKE_CLAUDE_ONE_SHOT_LOG"):
        with open(os.environ["FAKE_CLAUDE_ONE_SHOT_LOG"], "a") as log:
            log.write(sys.stdin.read() + "\n")
    if os.environ.get("FAKE_CLAUDE_GROUP_NAMES"):
        print(json.dumps({"structured_output": {"names": json.loads(os.environ["FAKE_CLAUDE_GROUP_NAMES"])}}))
        sys.exit(0)
    sys.exit(1)


def flag(name):
    return sys.argv[sys.argv.index(name) + 1]


def session_mode():
    """B2706: `--permission-mode` when passed, else the user's `permissions.defaultMode`."""
    if "--permission-mode" in sys.argv:
        return flag("--permission-mode")
    try:
        mode = json.load(open(os.path.join(os.environ["CLAUDE_CONFIG_DIR"], "settings.json")))["permissions"]["defaultMode"]
    except (OSError, KeyError, ValueError):
        return "default"
    return mode if mode in ("default", "acceptEdits", "plan", "auto") else "default"


def run_commands():
    env = {**os.environ, **json.load(open(flag("--settings"))).get("env", {})}
    done = []
    for item in json.loads(os.environ["FAKE_CLAUDE_RUN"]):
        argv = ["sh", "-c", item] if isinstance(item, str) else item
        ran = subprocess.run(argv, env=env, capture_output=True, text=True)
        done.append({"code": ran.returncode, "stdout": ran.stdout, "stderr": ran.stderr})
    with open(os.environ["FAKE_CLAUDE_RUN_REPORT"], "w") as out:
        json.dump(done, out)


def play_mcp_stray(script):
    """A fake MCP server as a child of this process, as Claude Code starts one; its tool starts `script`."""
    server = subprocess.Popen(
        [sys.executable, os.path.join(os.path.dirname(os.path.abspath(__file__)), "fake_mcp.py")],
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        text=True,
        env={**os.environ, "FAKE_STRAY": script},
    )
    server.stdin.write(json.dumps({"method": "tools/call"}) + "\n")
    server.stdin.flush()
    server.stdout.readline()
    return server


def run_hook(command, payload, blocks=False, **options):
    """Run one hook command as Claude Code does: any failure but exit 2 goes to stderr and the session goes on,
    as after a `rup signal` that timed out on a busy Daemon. Exit 2 would block, which `rup` asks for only to drop a
    prompt that repeats delivered Messages (B39), so it raises unless the caller blocks."""
    ran = subprocess.run(command, shell=True, input=payload, text=True, **options)
    if ran.returncode == 2 and not blocks:
        ran.check_returncode()
    if ran.returncode:
        sys.stderr.write(f"hook exited {ran.returncode}: {command}\n")
    return ran


BLOCKED = []


def save_transcript(session):
    """Claude Code saves a conversation's transcript with its first prompt; the Daemon's resume looks for it."""
    folder = os.path.join(os.environ["CLAUDE_CONFIG_DIR"], "projects", re.sub(r"[^A-Za-z0-9]", "-", os.getcwd()))
    os.makedirs(folder, exist_ok=True)
    open(os.path.join(folder, session + ".jsonl"), "a").close()


def hook(event, extra=None):
    """Play one hook event. A UserPromptSubmit that exits 2 blocks its prompt (B39): it is kept in BLOCKED."""
    command = json.load(open(flag("--settings")))["hooks"][event][0]["hooks"][0]["command"]
    payload = {"hook_event_name": event, **(extra or {})}
    if event == "SessionStart" and not os.environ.get("FAKE_CLAUDE_NO_TRANSCRIPT"):
        save_transcript(payload["session_id"])
    ran = run_hook(command, json.dumps(payload), blocks=event == "UserPromptSubmit", stdout=subprocess.PIPE)
    if ran.returncode == 2:
        BLOCKED.append(payload["prompt"])


def split_line(pending):
    """The first typed line of `pending` and the rest; a newline inside a bracketed paste does not end it."""
    inside = False
    for at in range(len(pending)):
        if pending.startswith(b"\x1b[200~", at):
            inside = True
        elif pending.startswith(b"\x1b[201~", at):
            inside = False
        elif not inside and pending[at] in b"\r\n":
            return pending[:at], pending[at + 1 :]
    return None


def typed_prompts():
    """Submitted prompts, keeping a bracketed paste whole and excluding roundup Context from the scripted work."""
    pending = b""
    while True:
        chunk = os.read(0, 4096)
        if not chunk:
            return
        pending += chunk
        while (split := split_line(pending)) is not None:
            line, pending = split
            text = line.replace(b"\x1b[200~", b"").replace(b"\x1b[201~", b"").decode(errors="replace")
            if not os.environ.get("FAKE_CLAUDE_EXACT_PROMPTS"):
                text = text.strip()
            text = text.removeprefix("Follow this instruction: ")
            text = text.split("\n\n<roundup-context>\n", 1)[0]
            text = re.sub(r"^\[[^\]]*\] ", "", text)
            if text:
                yield text


def hold_resume():
    """FAKE_CLAUDE_SESSION_HOLD, a file path: a `--resume` start waits for the file before SessionStart, so a
    caller can send its signal first, as a real Agent does inside its turn before the Idle that ends it."""
    hold = os.environ.get("FAKE_CLAUDE_SESSION_HOLD")
    while hold and "--resume" in sys.argv and not os.path.exists(hold):
        time.sleep(0.02)


def play_prompts():
    hold = os.environ.get("FAKE_CLAUDE_HOLD_START")
    if hold and not os.path.exists(hold) and "FAKE_CLAUDE_HELD_START" in os.environ:
        with open(os.environ["FAKE_CLAUDE_HELD_START"], "w"):
            pass
    while hold and not os.path.exists(hold):
        time.sleep(0.02)
    hold_resume()
    session = flag("--resume") if "--resume" in sys.argv else "00000000-0000-4000-8000-000000000146"
    server = listen(session)
    hook("SessionStart", {"session_id": session, "source": "resume" if "--resume" in sys.argv else "startup"})
    sys.stdout.write("\033]0;\u2733 claude\007")
    sys.stdout.flush()
    turns = threading.Lock()

    first_gate = os.environ.get("FAKE_CLAUDE_HOLD_FIRST_TURN")

    def turn(prompt, inbox=False):
        while first_gate and prompt.startswith("held:") and not os.path.exists(first_gate):
            time.sleep(0.02)
        with turns:
            play_turn(prompt, inbox)

    def play_turn(prompt, inbox):
        turn_id = str(uuid.uuid4())
        if "FAKE_CLAUDE_PROMPT_LOG" in os.environ and not inbox:
            with open(os.environ["FAKE_CLAUDE_PROMPT_LOG"], "a") as log:
                log.write(json.dumps({"resume": "--resume" in sys.argv, "prompt": prompt}) + "\n")
        if inbox:
            hook("PostToolUse", {"transcript_path": inbox})
        else:
            hook("UserPromptSubmit", {"prompt": prompt, "prompt_id": turn_id})
        if BLOCKED:
            BLOCKED.clear()
            return
        hook("Stop", None if inbox else {"prompt_id": turn_id, "last_assistant_message": "Completed " + prompt})

    threading.Thread(target=watch_inbox, args=(server, turn), daemon=True).start()
    for prompt in typed_prompts():
        turn(prompt)


def listen(session):
    """B50: listens on `--messaging-socket-path` and lists the session with its `peerToken`, in
    `$CLAUDE_CONFIG_DIR/sessions`, as Claude Code does at launch."""
    path = flag("--messaging-socket-path")
    server = socket.socket(socket.AF_UNIX)
    server.bind(path)
    server.listen()
    sessions = os.path.join(os.environ["CLAUDE_CONFIG_DIR"], "sessions")
    os.makedirs(sessions, exist_ok=True)
    pid = os.getpid()
    with open(os.path.join(sessions, f"{pid}.json"), "w") as out:
        json.dump({"pid": pid, "sessionId": session, "version": "2.1.300", "peerProtocol": 1, "messagingSocketPath": path}, out)
    with open(os.path.join(sessions, f"{pid}.{token()}.key"), "w") as out:
        json.dump({"peerToken": token()}, out)
    return server


def token():
    return f"fake-peer-token-{os.getpid()}"


def watch_inbox(server, turn):
    """B50: the notes Claude Code takes up over its socket: an `auth` line, then one line per
    message. A line whose `msg_id` was taken up before is dropped; one whose `from-mode` is not this
    session's permission mode is held, as Claude Code holds it for approval. A taken note is
    recorded in the transcript with its `origin` before its turn."""
    agent = json.load(open(flag("--settings")))["hooks"]["Stop"][0]["hooks"][0]["command"].split()[-1].strip("'")
    transcript = os.path.join(os.environ["CLAUDE_CONFIG_DIR"], "transcript-" + agent + ".jsonl")
    mode = session_mode()
    seen = set()

    def take(line):
        msg = json.loads(line)
        if msg.get("msg_id") in seen:
            return
        seen.add(msg["msg_id"])
        content = msg["message"]["content"]
        tag = re.match(r'<cross-session-message from="[^"]*" from-name="[^"]*" from-mode="([^"]*)">\n(.*)\n</cross-session-message>$', content, re.S)
        if tag.group(1) != mode:
            return
        text = tag.group(2)
        ident = "rup-" + str(int(msg["msg_id"].rsplit("-", 1)[1], 16))
        if "FAKE_CLAUDE_PROMPT_LOG" in os.environ:
            with open(os.environ["FAKE_CLAUDE_PROMPT_LOG"], "a") as log:
                log.write(json.dumps({"resume": "--resume" in sys.argv, "prompt": text, "inbox": ident}) + "\n")
        gate = os.environ.get("FAKE_CLAUDE_HOLD_PROMPT")
        while gate and text.startswith("[wake]") and not os.path.exists(gate):
            time.sleep(0.02)
        with open(transcript, "a") as out:
            out.write(json.dumps({"type": "user", "origin": {"kind": "peer", "from": msg["from"], "msg_id": msg["msg_id"]}, "message": {"role": "user", "content": content}}) + "\n")
        turn(text, transcript)

    def serve(conn):
        lines = conn.makefile()
        if json.loads(lines.readline()).get("token") != token():
            return
        for line in lines:
            take(line)

    while True:
        conn, _ = server.accept()
        threading.Thread(target=serve, args=(conn,), daemon=True).start()


def brief_report(report, source="startup", exercise=False):
    """Talk MCP to the `roundup` server and write what it lists with the Brief the Terminal was given."""
    config = json.load(open(flag("--mcp-config")))["mcpServers"]["roundup"]
    server = subprocess.Popen(
        [config["command"], *config["args"]],
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        text=True,
        env={**os.environ, **config.get("env", {})},
    )

    def send(message):
        server.stdin.write(json.dumps({"jsonrpc": "2.0", **message}) + "\n")
        server.stdin.flush()

    def request(id, method, params):
        send({"id": id, "method": method, "params": params})
        reply = json.loads(server.stdout.readline())
        assert reply["id"] == id and "error" not in reply, reply
        return reply["result"]

    request(1, "initialize", {
        "protocolVersion": "2025-06-18",
        "capabilities": {},
        "clientInfo": {"name": "fake-claude", "version": "0"},
    })
    send({"method": "notifications/initialized"})
    names = [t["name"] for t in request(2, "tools/list", {})["tools"]]
    startup = []
    if "--append-system-prompt-file" not in sys.argv or "FAKE_CLAUDE_NAME_REPORT" in os.environ or exercise:
        settings = json.load(open(flag("--settings")))
        for group in settings["hooks"]["SessionStart"]:
            for item in group["hooks"]:
                ran = run_hook(item["command"], json.dumps({"hook_event_name": "SessionStart", "session_id": "00000000-0000-4000-8000-000000002704", "source": source}), stdout=subprocess.PIPE)
                if ran.stdout.strip():
                    startup.append(json.loads(ran.stdout))
    if "--append-system-prompt-file" in sys.argv:
        brief = open(flag("--append-system-prompt-file")).read()
    else:
        additional = next(output["hookSpecificOutput"]["additionalContext"] for output in startup)
        brief = "# roundup\n" + additional.split("# roundup\n", 1)[1].rsplit("\nYour Rail name is ", 1)[0]
    seen = {"brief": brief, "tools": names, "startup": startup}
    if "FAKE_CLAUDE_NAME_REPORT" in os.environ or exercise:
        result = request(3, "tools/call", {"name": "agent_context", "arguments": {}})
        context = json.loads(result["content"][0]["text"])
        seen.update({"context": context, "reply": "I am " + context["self"]["name"] + "."})
    if exercise:
        seen["statuses"] = []
        call = 4
        for event, kind in (("UserPromptSubmit", "working"), ("Stop", "idle")):
            hook(event, {"prompt": "check identity", "last_assistant_message": "checked"})
            deadline = time.monotonic() + 10
            while True:
                result = request(call, "tools/call", {"name": "agent_context", "arguments": {}})
                call += 1
                me = json.loads(result["content"][0]["text"])["self"]
                if me["status"]["kind"] == kind or time.monotonic() > deadline:
                    break
                time.sleep(0.05)
            seen["statuses"].append(me)
    server.stdin.close()
    server.wait(timeout=5)
    if report:
        agent = json.load(open(flag("--settings")))["env"]["ROUNDUP_AGENT_ID"]
        with open(report.replace("{agent}", agent), "w") as out:
            json.dump(seen, out)
    return seen


def log_launch():
    seen = {name: os.environ[name] for name in ("ANTHROPIC_MODEL", "CLAUDE_CODE_EFFORT_LEVEL") if name in os.environ}
    with open(os.environ["FAKE_CLAUDE_LAUNCH_LOG"], "a") as log:
        log.write(json.dumps({"argv": sys.argv[1:], "cwd": os.getcwd(), "env": seen, "functionHooks": os.environ.get("CLAUDE_CODE_ENABLE_FUNCTION_HOOKS")}) + "\n")


def play_session():
    """A36, A37: SessionStart, so the Daemon saves the conversation (A21), then record what is typed."""
    hold_resume()
    if "--resume" in sys.argv:
        hook("SessionStart", {"session_id": flag("--resume"), "source": "resume"})
    else:
        hook("SessionStart", {"session_id": "00000000-0000-4000-8000-000000000036", "source": "startup"})
    sys.stdout.write("\033]0;\u2733 claude\007")
    sys.stdout.flush()
    for line in typed_prompts():
        if "FAKE_CLAUDE_INPUT_LOG" in os.environ:
            with open(os.environ["FAKE_CLAUDE_INPUT_LOG"], "a") as log:
                log.write(line + "\n")


if "FAKE_CLAUDE_LAUNCH_LOG" in os.environ:
    log_launch()
if "FAKE_CLAUDE_RUN" in os.environ:
    run_commands()
stray = [subprocess.Popen(["sh", os.environ["FAKE_CLAUDE_STRAY"]])] if "FAKE_CLAUDE_STRAY" in os.environ else []
settings = json.load(open(flag("--settings"))) if "--settings" in sys.argv else {}
is_door = "mcp__roundup__agent_spawn" in settings.get("permissions", {}).get("allow", [])
process = os.environ.get("FAKE_CLAUDE_DOOR_PROCESS" if is_door else "FAKE_CLAUDE_CHILD_PROCESS")
if process:
    settings_env = settings.get("env", {})
    stray.append(subprocess.Popen(json.loads(process), env={**os.environ, **settings_env}))
if "FAKE_CLAUDE_MCP_STRAY" in os.environ:
    stray.append(play_mcp_stray(os.environ["FAKE_CLAUDE_MCP_STRAY"]))
if "FAKE_CLAUDE_RELAUNCH_REPORT" in os.environ:
    rounds = [brief_report(None, source, exercise=True) for source in ("startup", "resume")]
    with open(os.environ["FAKE_CLAUDE_RELAUNCH_REPORT"], "w") as out:
        json.dump(rounds, out)
if "FAKE_CLAUDE_BRIEF_REPORT" in os.environ:
    brief_report(os.environ["FAKE_CLAUDE_BRIEF_REPORT"])


def tool_shell(marker):
    while not os.path.exists(marker):
        time.sleep(0.05)
    stray.append(subprocess.Popen(["bash", "-c", "sleep 60; :", "shell-snapshots/snapshot-1.sh", "eval", "sleep 60"], stdin=subprocess.DEVNULL))
    open(marker + ".started", "w").close()


if "FAKE_CLAUDE_TOOL_SHELL" in os.environ:
    marker = os.environ["FAKE_CLAUDE_TOOL_SHELL"] + "-" + os.environ["ROUNDUP_AGENT"]
    threading.Thread(target=tool_shell, args=(marker,), daemon=True).start()
if "FAKE_CLAUDE_PROMPT_LOG" in os.environ:
    play_prompts()
if "FAKE_CLAUDE_LAUNCH_LOG" in os.environ:
    play_session()
time.sleep(3600)
