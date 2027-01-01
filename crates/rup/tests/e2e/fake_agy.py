#!/usr/bin/env python3
"""Stands in for `agy` in the end-to-end tests.

It does only what the agy TUI does that roundup can see: it is started with `--add-dir <dir>`
(a workspace holding `.agents/hooks.json`), `--settings <json>` and an optional prompt flag. Its
hook payloads are the ones recorded from a real session (`crates/agents/src/agy/recorded/`).

  FAKE_AGY_LAUNCH_LOG a file path (AY2): each start appends one JSON line {"argv", "env", "hooks"}:
                      the arguments it was started with, the ROUNDUP_AGENT_ID, PATH and
                      AGY_CLI_OSC7501 it saw, and the `.agents/hooks.json` it found in its added
                      workspace
  FAKE_AGY_REPLAY     a recorded sequence JSON file (`crates/agents/src/agy/recorded/*.json`, AY7):
                      replays each `osc` as `ESC ] <osc> BEL` and runs the launch hook command for
                      each `hook` payload; when `FAKE_AGY_WAIT_STDIN=1`, waits for 1 byte on stdin
                      before replaying and again after each prompt `state=blocked`
  FAKE_AGY_START_DELAY_MS (SD4): sleeps that long before the interactive start Signal.
  FAKE_AGY_DROP_EARLY_INPUT=1 (AY36): whatever reached stdin before that delay ended is lost, as input
                      written while a TUI is still starting may be.
  FAKE_AGY_WRITE_PATH (SD3): a file to create. Under a further `--add-dir` it is created silently;
                      elsewhere agy raises a permission prompt (`state=blocked`) and waits for 1 byte on
                      stdin. FAKE_AGY_WRITE_LOG then receives `wrote` or `denied`, and `stdin=<n>`
                      for the bytes that reached stdin in the following second.
  FAKE_AGY_REPORT_LOG (SD4): after the first `Stop`, files a report with `rup message report`
                      through FAKE_AGY_RUP and logs its exit code and stderr as one JSON line.
  FAKE_AGY_ESC_IDLE=1 (AY20): while the first turn is held, an Escape on stdin ends the turn with no
                      `Stop`: the Terminal reports `state=idle` and nothing else.
  FAKE_AGY_SKIP_PRE_INVOCATION=1 (AY19): the opening turn fires no `PreInvocation`, as a long tool call
                      before the first model call fires none.
  FAKE_AGY_INTERACTIVE=1 (AY8-AY10): fires `SessionStart`, runs `--prompt-interactive` through
                      `PreInvocation` -> `Stop` (pausing before `Stop` while `FAKE_AGY_HOLD_FIRST_TURN`
                      names a file that does not yet exist), and accepts typed prompts on stdin,
                      logging each to `FAKE_AGY_PROMPT_LOG` and firing `PreInvocation` -> `Stop`

It then sleeps until the Daemon stops it.
"""
import json
import os
import subprocess
import sys
import time
import uuid

if sys.argv[1:2] in (["models"], ["usage"]) or sys.argv[1:3] == ["login", "--status"]:
    sys.exit(0)

argv = sys.argv[1:]
try:
    workspace = argv[argv.index("--add-dir") + 1]
    with open(os.path.join(workspace, ".agents", "hooks.json")) as file:
        hooks = json.load(file)
except (ValueError, IndexError, OSError):
    workspace = None
    hooks = None

roundup_hooks = (hooks or {}).get("roundup", {})


def fire_hook(payload):
    event_name = payload.get("hookEventName")
    for handler in roundup_hooks.get(event_name) or []:
        cmd = handler.get("command")
        if cmd:
            subprocess.run(
                ["sh", "-c", cmd],
                input=json.dumps(payload).encode("utf-8"),
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
                check=False,
            )


def file_report(report_log):
    import hashlib
    import socket

    agent = os.environ["ROUNDUP_AGENT"]
    sock = socket.socket(socket.AF_UNIX)
    sock.settimeout(10)
    sock.connect(os.environ["RUPD_SOCKET"])
    reader = sock.makefile("rb")
    counter = 0

    def call(method, params):
        nonlocal counter
        counter += 1
        sock.sendall(
            (json.dumps({"jsonrpc": "2.0", "id": counter, "method": method, "params": params}) + "\n").encode()
        )
        while True:
            reply = json.loads(reader.readline())
            if reply.get("id") == counter:
                return reply.get("result")

    call("daemon.identify", {"actor": {"kind": "agent", "id": agent, "parent": None}})
    instructions = call("agent.instructions", {"id": agent})
    project = instructions["project"]
    delivery = instructions["deliveries"][-1]["id"]
    text = b"parser checked"
    with open(os.path.join(project, "output.txt"), "wb") as out:
        out.write(text)
    pub = call(
        "deliverable.publish",
        {"key": "sd4", "title": "Parser", "target": {"kind": "file", "path": "output.txt"}},
    )
    done = subprocess.run(
        [
            os.environ["FAKE_AGY_RUP"], "message", "report", "sd4", delivery,
            "Parser checked", "Nothing", "--target", json.dumps({"id": "parser", "revision": "v1"}),
            "--output", json.dumps({"project": pub["project"], "id": pub["id"]}),
            "--state", json.dumps("reported"),
            "--check", json.dumps({"kind": "publication", "sha256": hashlib.sha256(text).hexdigest()}),
            "--json",
        ],
        capture_output=True,
        text=True,
    )
    with open(report_log, "w") as out:
        out.write(json.dumps({"code": done.returncode, "stderr": done.stderr}) + "\n")


log = os.environ.get("FAKE_AGY_LAUNCH_LOG")
if log:
    plugins = None
    if workspace:
        try:
            with open(os.path.join(workspace, ".agents", "plugins.json")) as file:
                plugins = json.load(file)
        except OSError:
            plugins = None
    names = ("ROUNDUP_AGENT_ID", "PATH", "AGY_CLI_OSC7501")
    with open(log, "a") as out:
        out.write(
            json.dumps(
                {
                    "argv": argv,
                    "env": {name: os.environ.get(name) for name in names},
                    "hooks": hooks,
                    "plugins": plugins,
                }
            )
            + "\n"
        )

# outside the interactive mode, which has its own start delay, input is read from the start
if os.environ.get("FAKE_AGY_INTERACTIVE") != "1":
    sys.stdout.write("\x1b[?2004h")
    sys.stdout.flush()

write_path = os.environ.get("FAKE_AGY_WRITE_PATH")
if write_path:
    import select

    extra = [argv[i + 1] for i, arg in enumerate(argv[:-1]) if arg == "--add-dir"][1:]
    allowed = any(write_path.startswith(os.path.join(d, "")) for d in extra)
    if allowed:
        os.makedirs(os.path.dirname(write_path), exist_ok=True)
        with open(write_path, "w") as out:
            out.write("export {}\n")
    else:
        sys.stdout.write("\x1b]7501;state=working:app=antigravity\x07")
        sys.stdout.write(
            "\x1b]7501;state=blocked:kind=permission:app=antigravity:msg=QXBwcm92ZSB3cml0ZQ==\x07"
        )
        sys.stdout.flush()
    ready, _, _ = select.select([0], [], [], 1.0)
    received = len(os.read(0, 4096)) if ready else 0
    with open(os.environ["FAKE_AGY_WRITE_LOG"], "w") as out:
        out.write(("wrote" if allowed else "denied") + f"\nstdin={received}\n")

replay_path = os.environ.get("FAKE_AGY_REPLAY")
if replay_path:
    wait_stdin = os.environ.get("FAKE_AGY_WAIT_STDIN") == "1"
    if wait_stdin:
        os.read(0, 1)
    with open(replay_path) as file:
        events = json.load(file)
    for entry in events:
        if "osc" in entry:
            osc = entry["osc"]
            sys.stdout.write(f"\x1b]{osc}\x07")
            sys.stdout.flush()
            if wait_stdin and "state=blocked" in osc and "kind=auth" not in osc:
                os.read(0, 1)
        elif "hook" in entry:
            fire_hook(entry["hook"])

if os.environ.get("FAKE_AGY_INTERACTIVE") == "1":
    conv_id = str(uuid.uuid4())
    cwd = os.getcwd()
    if os.environ.get("FAKE_AGY_ESC_IDLE") == "1":
        import termios
        import tty

        tty.setcbreak(0, termios.TCSANOW)
    time.sleep(int(os.environ.get("FAKE_AGY_START_DELAY_MS", "0")) / 1000)
    if os.environ.get("FAKE_AGY_DROP_EARLY_INPUT") == "1":
        import termios
        import tty

        tty.setraw(0, termios.TCSAFLUSH)
    # the real agy turns bracketed paste on once its TUI reads input
    sys.stdout.write("\x1b[?2004h")
    sys.stdout.flush()
    opening = next(
        (arg.split("=", 1)[1] for arg in argv if arg.startswith("--prompt-interactive=")),
        None,
    )
    fire_hook(
        {
            "hookEventName": "SessionStart",
            "conversationId": conv_id,
            "cwd": cwd,
        }
    )
    if opening is not None:
        if os.environ.get("FAKE_AGY_SKIP_PRE_INVOCATION") != "1":
            fire_hook(
                {
                    "hookEventName": "PreInvocation",
                    "conversationId": conv_id,
                    "cwd": cwd,
                    "lastUserInput": opening,
                }
            )
        hold_file = os.environ.get("FAKE_AGY_HOLD_FIRST_TURN")
        interrupted = False
        if hold_file:
            import select

            if os.environ.get("FAKE_AGY_ESC_IDLE") == "1":
                sys.stdout.write("\x1b]7501;state=working:app=antigravity\x07")
                sys.stdout.flush()
            while not os.path.exists(hold_file):
                if os.environ.get("FAKE_AGY_ESC_IDLE") == "1":
                    ready, _, _ = select.select([0], [], [], 0.02)
                    if ready and b"\x1b" in os.read(0, 4096):
                        sys.stdout.write("\x1b]7501;state=idle:app=antigravity\x07")
                        sys.stdout.flush()
                        interrupted = True
                        break
                else:
                    time.sleep(0.02)
        if not interrupted:
            fire_hook(
                {
                    "hookEventName": "Stop",
                    "conversationId": conv_id,
                    "cwd": cwd,
                    "fullyIdle": True,
                    "terminationReason": "COMPLETED",
                }
            )
    report_log = os.environ.get("FAKE_AGY_REPORT_LOG")
    if report_log:
        file_report(report_log)
    prompt_log = os.environ.get("FAKE_AGY_PROMPT_LOG")
    buf = ""
    acc = ""
    in_paste = False
    while True:
        chunk = os.read(0, 4096)
        if not chunk:
            break
        buf += chunk.decode("utf-8", errors="replace")
        while True:
            if in_paste:
                end = buf.find("\x1b[201~")
                if end == -1:
                    break
                acc += buf[:end]
                buf = buf[end + 6 :]
                in_paste = False
                continue
            start = buf.find("\x1b[200~")
            cr = buf.find("\r")
            nl = buf.find("\n")
            ends = [idx for idx in (cr, nl) if idx != -1]
            sub = min(ends) if ends else -1
            if start != -1 and (sub == -1 or start < sub):
                acc += buf[:start]
                buf = buf[start + 6 :]
                in_paste = True
                continue
            if sub == -1:
                break
            text = (acc + buf[:sub]).strip()
            acc = ""
            buf = buf[sub + 1 :]
            if not text:
                continue
            if prompt_log:
                with open(prompt_log, "a") as out:
                    out.write(json.dumps(text) + "\n")
            fire_hook(
                {
                    "hookEventName": "PreInvocation",
                    "conversationId": conv_id,
                    "cwd": cwd,
                    "lastUserInput": text,
                }
            )
            fire_hook(
                {
                    "hookEventName": "Stop",
                    "conversationId": conv_id,
                    "cwd": cwd,
                    "fullyIdle": True,
                    "terminationReason": "COMPLETED",
                }
            )

time.sleep(3600)
