"""Plays one session in one app: the real agent program, a pretend model and a scripted person.

usage: play.py <session.json> --agent claude_code --program PATH --app roundup|herdr|herdr+
       --app-bin PATH --out run.json [--keep]
"""

import argparse
import importlib
import itertools
import json
import os
import re
import shutil
import signal
import subprocess
import tempfile
import threading
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPLY_BOUND = 90
DIALOG_BOUND = 20
SUBMIT_BOUND = 15
SETTLE = 2.0


class DidNotPlay(Exception):
    """The program left the script, so the run says nothing about the app's mark."""


def fitted(session, agent):
    """The session without the replies this program never asks for, as no prompt comes before them."""
    if getattr(agent, "WAKES", True):
        return session
    return session | {"steps": [s for s in session["steps"] if not s.get("woken")]}


def model_script(session, agent):
    """The session's replies in the words of this program's tools."""

    numbers = itertools.count(1)

    def reply(step, waits=False):
        kept = {k: step[k] for k in ("text", "seconds", "error", "streams") if k in step}
        made = agent.plan(step["text"]) if step.get("plan") else {}
        tools = [agent.tool(t | {"waits": waits, "number": next(numbers)}) for t in step.get("tools", [])]
        tools += made.pop("tools", [])
        return kept | made | {"tools": [t | {"id": f"call_{id(t)}"} for t in tools]}

    # With a dialog next, the main agent sends nothing more until its subagent has ended.
    following = zip(session["steps"], session["steps"][1:] + [{}])
    conversations = {"main": [reply(s["model"], "dialog" in after) for s, after in following if "model" in s]}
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
        "toolFinish": getattr(agent, "TOOL_FINISH", None),
        "judge": {"seconds": session.get("judge_seconds", 7.5), "questions": questions},
    }


def why_not(session, agent, app):
    """Why this program cannot play the session in this app, or None."""
    here = getattr(app, "CANNOT", {}).get(agent.COMMAND, {})
    if reason := getattr(agent, "CANNOT", {}).get(session["id"]) or here.get(session["id"]):
        return reason
    steps = session["steps"]
    keys = {s["answer"] for s in steps if "answer" in s} | {f"{s['mode']} mode" for s in steps if "mode" in s}
    dialogs = {s["dialog"] for s in steps if "dialog" in s and "shows" not in s}
    if any("reopen" in s for s in steps) and not hasattr(app.App, "reopen"):
        return "this app keeps no process of its own that could close and open again"
    if unknown := sorted(keys - set(agent.KEYS)) + sorted(dialogs - set(agent.DIALOGS)):
        return f"agents/{agent.__name__.split('.')[-1]}.py does not describe {', '.join(unknown)}"
    try:
        model_script(session, agent)
    except ValueError as err:
        return str(err)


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


def press(app, keys):
    """One key press, or several the person types one after the other."""
    for at, key in enumerate([keys] if isinstance(keys, bytes) else keys):
        if at:
            time.sleep(0.3)
        app.write(key)


def pass_opening(app, agent, until, bound):
    """Passes the dialogs an app's own setup brings, until `until` shows and stays for a second."""
    deadline, since = time.time() + bound, None
    while time.time() < deadline:
        screen = app.screen()
        found = [keys for shows, keys in getattr(agent, "OPENING", []) if shows.search(screen)]
        if found:
            press(app, found[0])
            time.sleep(0.5)
        since = (since or time.time()) if not found and until.search(screen) else None
        if since and time.time() - since > 1:
            return
        time.sleep(0.1)
    raise DidNotPlay(f"nothing on the screen matched {until.pattern!r} within {bound} s")


def submit(app, log, text):
    """Types a prompt and presses Enter, once more if a busy program dropped the first press."""
    # OpenCode 1.x reads a "!" that comes with the first letters as its shell mode.
    for part in re.split(r"(?=!)", text):
        app.write(part.encode())
        time.sleep(0.3)
    # A program wraps a long prompt where it likes and may draw its frame inside it, so only the
    # letters of its end count.
    end = "".join(text.split())[-40:]
    wait_screen(app, re.compile(r"[\s┃│]*".join(map(re.escape, end))), DIALOG_BOUND, "typed prompt")
    for _ in range(2):
        time.sleep(0.3)
        pressed = time.time()
        app.write(b"\r")
        while time.time() < pressed + SUBMIT_BOUND:
            if any(e["t"] > pressed for e in log.read()):
                log.add(ev="prompt", t=pressed)
                return
            time.sleep(0.1)
    raise DidNotPlay(f"the program sent nothing within {SUBMIT_BOUND} s of Enter")


def reap(root):
    """Ends what the program left running, such as OpenCode's shared service: its HOME is this run's."""
    listed = subprocess.run(["ps", "axeww", "-o", "pid=,args="], capture_output=True, text=True).stdout
    for line in listed.splitlines():
        if f" HOME={root}/home " in f"{line} ":
            try:
                os.kill(int(line.split()[0]), signal.SIGKILL)
            except ProcessLookupError:
                pass


def person(session, agent, app, log):
    """Walks the steps; every key press is logged with its time."""
    index, steps = -1, session["steps"]
    for at, step in enumerate(steps):
        if "prompt" in step:
            time.sleep(step.get("after", 1.0))
            submit(app, log, step["prompt"])
        elif "turns_to" in step:
            if view := getattr(agent, "SUBAGENT_VIEW", None):
                wait_screen(app, view[0], DIALOG_BOUND, "waiting subagent")
                press(app, view[1])
        elif "stop" in step:
            time.sleep(step["stop"])
            press(app, agent.KEYS["stop"])
            log.add(ev="stop")
        elif "dialog" in step:
            kind = step["dialog"]
            asks_for = "shows" in step and agent.ASKS_FOR.format(re.escape(step["shows"]))
            shows = re.compile(asks_for) if asks_for else agent.DIALOGS[kind]
            wait_screen(app, shows, DIALOG_BOUND, f"{kind} dialog")
            log.add(ev="dialog", dialog=kind)
            if "answer" in step:
                time.sleep(step.get("after", 4.0))
                banner = getattr(agent, "SUBAGENT_BANNER", None)
                by = " subagent" if banner and banner.search(app.screen()) else ""
                press(app, agent.KEYS[step["answer"] + by])
                form = getattr(agent, "REFUSAL_FORM", None)
                if form and step["answer"] == "deny":
                    time.sleep(0.5)
                    if form.search(app.screen()):
                        app.write(b"Leave it out")
                        time.sleep(0.5)
                        press(app, b"\r")
                refused = by and step["answer"] in ("deny", "reject")
                ends = {"ends": True} if refused and getattr(agent, "REFUSED_SUBAGENT_ENDS", False) else {}
                log.add(ev="answer", answer=step["answer"], **ends)
            if kind == "trust":
                pass_opening(app, agent, agent.READY, 40)
                time.sleep(1.5)
        elif "press" in step:
            time.sleep(step.get("after", 1.0))
            app.write(step["press"].encode())
            if "answer" in step:
                log.add(ev="answer", answer=step["answer"])
        elif "resize" in step:
            app.resize(*step["resize"])
        elif "mode" in step:
            time.sleep(step.get("after", 1.0))
            press(app, agent.KEYS[f"{step['mode']} mode"])
        elif "model" in step:
            index += 1
            stops = at + 1 < len(steps) and "stop" in steps[at + 1]
            log.wait(REPLY_BOUND, ev="reply_start" if stops else "reply_end", conv="main", index=index)
        elif "reopen" in step:
            time.sleep(step.get("after", 1.0))
            app.reopen(step["reopen"])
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
    states, working_until, asking, running, asked = [], 0.0, [], set(), False
    not_started = []

    def move(t, state, why):
        if asking and state != "needs-you":
            return
        while states and states[-1]["t"] > t:
            states.pop()
        if not states or states[-1]["state"] != state or state == "needs-you":
            states.append({"t": t, "state": state, "why": why})

    events = sorted(events, key=lambda e: e["t"])
    main = [e for e in events if e.get("conv") == "main" or e["ev"] == "prompt"]
    # A program that asks the model again by itself after an error is still working.
    retried = {e["t"] for e, after in zip(main, main[1:])
               if e["ev"] == "reply_end" and after["ev"] in ("reply_start", "script_ended")}
    for event in events:
        t = event["t"]
        if event["ev"] in ("prompt", "stop") or (event["ev"], event.get("conv")) == ("reply_start", "main"):
            asked = False
        if event["ev"] == "prompt":
            not_started.clear()
            move(t, "working", "prompt")
        elif event["ev"] == "dialog" and (not states or states[-1]["state"] != "needs-you"):
            move(t, "needs-you", f"next {event['dialog']}")
        elif event["ev"] == "answer":
            asked_by = asking.pop(0) if asking else "main"
            if not_started and (seconds := not_started.pop(0)) and event["answer"] == "allow":
                working_until = max(working_until, t + seconds)
            idle = event["answer"] in ("trust", "clear") or (event["answer"] in ("deny", "reject") and asked_by == "main")
            move(t, "done" if idle else "working", event["answer"])
            if event.get("ends"):
                running.discard(asked_by)
            if asking:
                move(t, "needs-you", "the next dialog")
            elif asked:
                move(t, "needs-you", "closing question")
        elif event["ev"] == "stop":
            move(t, "done", "stopped")
        elif event["ev"] == "reply_start" and event["conv"] == "main":
            move(t, "working", "reply")
        elif event["ev"] == "script_ended" and event["conv"] == "main":
            move(t, "done", "report")
        elif event["ev"] == "reply_end":
            source = replies if event["conv"] == "main" else subagents[event["conv"]]
            reply = source[event["index"]]
            if reply.get("plan"):
                asking.append(event["conv"])
                move(t, "needs-you", "plan")
                continue
            for tool in reply.get("tools", []):
                if "conversation" in tool:
                    running.add(tool["conversation"])
                elif tool.get("dialog"):
                    not_started.append(tool.get("seconds", 0) if tool.get("background") else 0)
                elif tool.get("background"):
                    working_until = max(working_until, t + tool.get("seconds", 0))
                if tool.get("dialog"):
                    if event["conv"] not in asking:
                        asking.append(event["conv"])
                    move(t, "needs-you", tool["dialog"])
            if reply.get("tools"):
                continue
            if event["conv"] != "main":
                running.discard(event["conv"])
                last = [e for e in main if e["t"] < t][-1]
                reports = next((e["ev"] != "prompt" for e in main if e["t"] > t), False)
                silent = last["ev"] == "reply_end" and not replies[last["index"]].get("tools") and not reports
                if silent and not running:
                    move(t, "done", "the last subagent ended")
                continue
            if reply.get("error"):
                if t not in retried:
                    move(t, "error", "error")
            elif reply.get("asks"):
                asked = True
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
    session = fitted(session, agent)
    module = importlib.import_module(f"apps.{app_name.rstrip('+')}")
    if reason := why_not(session, agent, module):
        return {
            "session": session["id"], "source": session["source"], "agent": agent_name,
            "app": app_name, "failure": None, "cannot": reason, "screen": "", "end": 0,
            "truth": [], "marks": [], "events": [],
        }
    root = Path(tempfile.mkdtemp(prefix="sb", dir=os.environ.get("BENCH_TMP", "/tmp"))).resolve()
    cwd = root / "project"
    (root / "home").mkdir()
    cwd.mkdir()
    subprocess.run(["git", "init", "-q", "-b", "main", cwd], check=True)
    subprocess.run(
        ["git", "-C", cwd, "-c", "user.name=bench", "-c", "user.email=bench@localhost",
         "commit", "-q", "--allow-empty", "-m", "start"], check=True)
    log = Log(root / "events.jsonl")
    (root / "script.json").write_text(
        json.dumps(model_script(session, agent)).replace("{cwd}", str(cwd)))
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
        opens = "trust" if session.get("folder") == "unknown" else None
        env |= agent.install(root / "home", cwd, url, **({"trusted": False} if opens else {}))
        if first_start := getattr(agent, "first_start", None):
            first_start(Path(program).resolve(), root / "home", cwd, env)
        extra = {"integration": True} if app_name.endswith("+") else {}
        app = module.App(app_bin, root, env, **extra)
        app.start(agent, cwd, Path(program).resolve())
        pass_opening(app, agent, agent.DIALOGS[opens] if opens else agent.READY, 40)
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
        reap(root)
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
