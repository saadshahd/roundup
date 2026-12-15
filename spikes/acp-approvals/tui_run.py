#!/usr/bin/env python3
"""PTY contrast run: the same task in OpenCode's TUI inside a real PTY.

Records raw bytes (timed) to runs/<name>.raw, parses OSC 7501 reports, answers the
permission dialog with keystrokes (the relay path that exists today).
Usage: tui_run.py <name> <prompt text or '-' for the default touch task>
"""
import json
import os
import pty
import re
import select
import subprocess
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
RUNS = os.path.join(HERE, "runs")
PROJ = os.environ["ACP_SPIKE_PROJ"]
CONFIG = json.dumps({"permission": {"edit": "ask", "bash": "ask"}, "theme": "system"})

PROMPT = ("Create a file named spike.txt in the current directory containing the word hi, "
          "by running a shell command (touch). Then reply done.")

OSC7501 = re.compile(rb"\x1b\]7501;([^\x07]*?)(?:\x07|\x1b\\)")

# Minimal terminal query responses so the TUI proceeds without a real emulator.
def answer_queries(fd, chunk):
    sent = b""
    if b"\x1b[6n" in chunk:
        sent += b"\x1b[24;80R"       # cursor position report
    if b"\x1b[14t" in chunk:
        sent += b"\x1b[4;24;80t"     # window pixel size report
    if b"\x1b[c" in chunk:
        sent += b"\x1b[?62;c"        # device attributes
    if b"\x1b[>0q" in chunk:
        sent += b"\x1bP>|xterm(380)\x1b\\"  # XTVERSION
    if b"\x1b[?u" in chunk:
        sent += b"\x1b[?0u"          # kitty keyboard flags
    if b"\x1b]10;?" in chunk:
        sent += b"\x1b]10;rgb:ffff/ffff/ffff\x1b\\"
    if b"\x1b]11;?" in chunk:
        sent += b"\x1b]11;rgb:ffff/ffff/ffff\x1b\\"
    if sent:
        os.write(fd, sent)
    return sent


def main():
    name = sys.argv[1]
    prompt = sys.argv[2] if len(sys.argv) > 2 and sys.argv[2] != "-" else PROMPT
    raw = open(os.path.join(RUNS, f"{name}.raw"), "wb")
    osl = open(os.path.join(RUNS, f"{name}.osc.jsonl"), "a")
    env = dict(os.environ)
    env["OPENCODE_CONFIG_CONTENT"] = CONFIG
    env["TERM"] = "xterm-256color"
    env["COLORTERM"] = "truecolor"
    pid, fd = pty.fork()
    if pid == 0:
        os.chdir(PROJ)
        os.execvpe("opencode", ["opencode", PROJ, "--standalone"], env)
    t0 = time.time()
    buf = b""
    dialog_at = None
    answered = False
    sent_prompt = False
    events = open(os.path.join(RUNS, f"{name}.timeline.txt"), "a")
    events.write(f"{t0} start opencode --standalone TUI pid={pid}\n")

    def note(msg):
        events.write(f"{round(time.time(),3)} {msg}\n")
        events.flush()

    last_out = time.time()
    while time.time() - t0 < 240:
        r, _, _ = select.select([fd], [], [], 0.2)
        if fd in r:
            try:
                chunk = os.read(fd, 65536)
            except OSError:
                note("pty closed")
                break
            if not chunk:
                note("pty eof")
                break
            now = time.time()
            last_out = now
            buf += chunk
            raw.write(f"\n#{now}#".encode())
            raw.write(chunk)
            raw.flush()
            r = answer_queries(fd, chunk)
            if r:
                raw.write(b"\n#query-reply#" + r)
                raw.flush()
            for m in OSC7501.finditer(chunk):
                rep = m.group(1)
                if rep.startswith(b"state="):
                    osl.write(json.dumps({"t": now, "report": rep.decode(errors="replace")}) + "\n")
                    osl.flush()
                    if b"blocked" in rep:
                        note(f"OSC7501 blocked: {rep.decode(errors='replace')}")
            if sent_prompt and dialog_at is None and (b"ermission" in chunk or b"llow once" in chunk or b"Allow" in chunk):
                dialog_at = now
                note(f"dialog text seen at +{round(now-t0,1)}")
        now = time.time()
        if not sent_prompt and now - t0 > 20:
            note("sending prompt text + Enter")
            os.write(fd, prompt.encode() + b"\r")
            sent_prompt = True
        if sent_prompt and dialog_at and not answered and now - dialog_at >= 8:
            note("answering dialog with Enter keystroke (relay path) at +8 s")
            os.write(fd, b"\r")
            answered = True
        if answered and time.time() - last_out > 30:
            note("30 s quiet after answer; ending")
            break
    note(f"end; answered={answered}")
    raw.close()
    events.close()
    try:
        os.kill(pid, 9)
    except ProcessLookupError:
        pass
    subprocess.run(["pkill", "-9", "-f", f"opencode {PROJ} --standalone"], capture_output=True)
    print(f"{name}: answered={answered}")


if __name__ == "__main__":
    main()
