"""Plays one session in one app: the real agent program, a pretend model and a scripted person.

usage: play.py <session.json> --agent claude_code --program PATH --app roundup|herdr|herdr+
       --app-bin PATH --out run.json [--keep]
"""

import argparse
import importlib
import json
import os
import re
import shutil
import subprocess
import tempfile
import threading
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPLY_BOUND = 90
DIALOG_BOUND = 20
SETTLE = 2.0


class DidNotPlay(Exception):
    """The program left the script, so the run says nothing about the app's mark."""


def model_script(session, agent):
    """The session's replies in the words of this program's tools."""

    def reply(step):
        tools = [agent.tool(t) | {"id": f"call_{id(t)}"} for t in step.get("tools", [])]
        return {k: step[k] for k in ("text", "seconds", "error") if k in step} | {"tools": tools}

    conversations = {"main": [reply(s["model"]) for s in session["steps"] if "model" in s]}
    for name, steps in session.get("subagents", {}).items():
        conversations[name] = [reply(s["model"]) for s in steps]
    questions = [
        {"message": s["model"]["text"][-60:], "question": s["model"]["asks"]}
        for s in session["steps"]
        if "model" in s and s["model"].get("asks")
    ]
    return {
        "conversations": conversations,
        "mainTools": agent.MAIN_TOOLS,
        "judge": {"seconds": session.get("judge_seconds", 7.5), "questions": questions},
    }


class Log:
    def __init__(self, path):
        self.path = path
        path.touch()

    def read(self):
        return [json.loads(line) for line in self.path.read_text().splitlines()]

    def add(self, **event):
        with self.path.open("a") as out:
            out.write(json.dumps({"t": time.time(), **event}) + "\n")

    def wait(self, bound, **want):
        deadline = time.time() + bound
        while time.time() < deadline:
            for event in self.read():
                if all(event.get(k) == v for k, v in want.items()):
                    return event
            time.sleep(0.05)
        raise DidNotPlay(f"nothing matched {want} within {bound} s")


def wait_screen(app, pattern, bound, what):
    deadline = time.time() + bound
    while time.time() < deadline:
        if pattern.search(app.screen()):
            return time.time()
        time.sleep(0.1)
    raise DidNotPlay(f"no {what} on the screen within {bound} s")


def person(session, agent, app, log):
    """Walks the steps; every key press is logged with its time."""
    index, steps = -1, session["steps"]
    for at, step in enumerate(steps):
        if "prompt" in step:
            time.sleep(step.get("after", 1.0))
            app.write(step["prompt"].encode())
            time.sleep(0.3)
            app.write(b"\r")
            log.add(ev="prompt")
        elif "stop" in step:
            time.sleep(step["stop"])
            app.write(agent.KEYS["stop"])
            log.add(ev="stop")
        elif "dialog" in step:
            kind = step["dialog"]
            shows = re.compile(step["shows"]) if "shows" in step else agent.DIALOGS[kind]
            wait_screen(app, shows, DIALOG_BOUND, f"{kind} dialog")
            log.add(ev="dialog", dialog=kind)
            if "answer" in step:
                time.sleep(step.get("after", 4.0))
                app.write(agent.KEYS[step["answer"]])
                log.add(ev="answer", answer=step["answer"])
        elif "press" in step:
            time.sleep(step.get("after", 1.0))
            app.write(step["press"].encode())
            if "answer" in step:
                log.add(ev="answer", answer=step["answer"])
        elif "resize" in step:
            app.resize(*step["resize"])
        elif "model" in step:
            index += 1
            stops = at + 1 < len(steps) and "stop" in steps[at + 1]
            log.wait(REPLY_BOUND, ev="reply_start" if stops else "reply_end", conv="main", index=index)
        elif "wait" in step:
            time.sleep(step["wait"])


def truth(session, events):
    """The true state over time, from what the model sent and what the person typed.

    Nothing here reads an app. A wait starts when the last byte of the reply that asks leaves the
    model, so the program's own drawing time counts the same against every app. Only the second of
    two questions in one reply starts when the program draws it, since nothing else tells when.
    Dialogs of the main agent and its subagents show one at a time, first asked first.
    """
    replies = [s["model"] for s in session["steps"] if "model" in s]
    subagents = {n: [s["model"] for s in steps] for n, steps in session.get("subagents", {}).items()}
    states, working_until, asking, running = [], 0.0, [], set()

    def move(t, state, why):
        if asking and state != "needs-you":
            return
        if not states or states[-1]["state"] != state or state == "needs-you":
            states.append({"t": t, "state": state, "why": why})

    for event in sorted(events, key=lambda e: e["t"]):
        t = event["t"]
        if event["ev"] == "prompt":
            move(t, "working", "prompt")
        elif event["ev"] == "dialog" and states[-1]["state"] != "needs-you":
            move(t, "needs-you", f"next {event['dialog']}")
        elif event["ev"] == "answer":
            asked_by = asking.pop(0) if asking else "main"
            ends = event["answer"] == "deny" and asked_by == "main"
            move(t, "done" if ends else "working", event["answer"])
            if asking:
                move(t, "needs-you", "the next dialog")
        elif event["ev"] == "stop":
            move(t, "done", "stopped")
        elif event["ev"] == "reply_start" and event["conv"] == "main":
            move(t, "working", "reply")
        elif event["ev"] == "reply_end":
            source = replies if event["conv"] == "main" else subagents[event["conv"]]
            reply = source[event["index"]]
            for tool in reply.get("tools", []):
                if tool.get("background"):
                    working_until = max(working_until, t + tool.get("seconds", 0))
                if "conversation" in tool:
                    running.add(tool["conversation"])
                if tool.get("dialog"):
                    if event["conv"] not in asking:
                        asking.append(event["conv"])
                    move(t, "needs-you", tool["dialog"])
            if reply.get("tools"):
                continue
            if event["conv"] != "main":
                running.discard(event["conv"])
                continue
            if reply.get("error"):
                move(t, "error", "error")
            elif reply.get("asks"):
                move(t, "needs-you", "closing question")
            elif running:
                continue
            elif t < working_until:
                states.append({"t": working_until, "state": "done", "why": "background ended"})
            else:
                move(t, "done", "report")
    return states


class Camera(threading.Thread):
    """Keeps each different screen with its time, so a wrong mark can be looked at later."""

    def __init__(self, app):
        super().__init__(daemon=True)
        self.app, self.frames, self.off = app, [], threading.Event()

    def run(self):
        while not self.off.wait(0.5):
            text = last_screen(self.app)
            if not self.frames or self.frames[-1]["text"] != text:
                self.frames.append({"t": time.time(), "text": text})

    def stop(self):
        self.off.set()
        self.join(5)
        return self.frames


def last_screen(app):
    try:
        return app.screen()
    except (AttributeError, RuntimeError, OSError) as err:
        return f"no screen: {err}"


def play(session, agent_name, program, app_name, app_bin, keep=False, film=False):
    agent = importlib.import_module(f"agents.{agent_name}")
    root = Path(tempfile.mkdtemp(prefix="sb", dir="/tmp"))
    cwd = root / "project"
    (root / "home").mkdir()
    cwd.mkdir()
    subprocess.run(["git", "init", "-q", "-b", "main", cwd], check=True)
    subprocess.run(
        ["git", "-C", cwd, "-c", "user.name=bench", "-c", "user.email=bench@localhost",
         "commit", "-q", "--allow-empty", "-m", "start"], check=True)
    log = Log(root / "events.jsonl")
    (root / "script.json").write_text(json.dumps(model_script(session, agent)))
    model = subprocess.Popen(
        ["node", HERE / "model.mjs", root / "script.json", log.path],
        stdout=subprocess.PIPE, text=True,
    )
    app, camera, failure, screen = None, None, None, ""
    try:
        url = json.loads(model.stdout.readline())["url"]
        keep_vars = ("PATH", "LANG", "TERM", "TMPDIR")
        env = {k: os.environ[k] for k in keep_vars if k in os.environ}
        env |= {"TERM": "xterm-256color", "LANG": "C.UTF-8"}
        env |= agent.install(root / "home", cwd, url)
        module = importlib.import_module(f"apps.{app_name.rstrip('+')}")
        extra = {"integration": True} if app_name.endswith("+") else {}
        app = module.App(app_bin, root, env, **extra)
        app.start(agent, cwd, Path(program).resolve())
        wait_screen(app, agent.READY, 40, "prompt")
        time.sleep(1.5)
        log.add(ev="ready")
        if film:
            camera = Camera(app)
            camera.start()
        person(session, agent, app, log)
        time.sleep(session.get("tail", SETTLE))
    except (DidNotPlay, RuntimeError, OSError) as err:
        failure = str(err)
        screen = last_screen(app)
    finally:
        marks = app.timeline() if app else []
        end = time.time()
        frames = camera.stop() if camera else []
        if app:
            app.stop()
        model.kill()
        model.wait()
        events = log.read()
        if keep:
            print(f"kept {root}")
        else:
            shutil.rmtree(root, ignore_errors=True)
    return {
        "session": session["id"], "source": session["source"], "agent": agent_name,
        "app": app_name, "failure": failure, "screen": screen, "end": end,
        "truth": truth(session, events), "marks": marks, "events": events, "frames": frames,
    }


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("session")
    for flag in ("--agent", "--program", "--app", "--app-bin", "--out"):
        parser.add_argument(flag, required=True)
    parser.add_argument("--keep", action="store_true")
    args = parser.parse_args()
    session = json.loads(Path(args.session).read_text())
    run = play(session, args.agent, args.program, args.app, args.app_bin, args.keep)
    Path(args.out).write_text(json.dumps(run, indent=1))
    print(json.dumps({k: run[k] for k in ("session", "app", "failure")}))
    raise SystemExit(1 if run["failure"] else 0)


if __name__ == "__main__":
    main()
