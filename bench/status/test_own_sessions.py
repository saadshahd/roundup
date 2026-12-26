"""python3 -m unittest: the owner's kit on an invented home folder, with a pretend reader and no plays."""

import json
import os
import pty
import sqlite3
import stat
import subprocess
import sys
import tempfile
import time
import unittest
from pathlib import Path

import closing
import own_sessions
from test_collect import CLAUDE, CODEX, START, opencode_messages, stamp

HERE = Path(__file__).resolve().parent
NEW = 40 * 86400

# Says `asks` where a question mark ends the text; the second reading calls every offer a question too.
READER = '''#!/usr/bin/env python3
import json, os, sys
from pathlib import Path
home = Path(os.environ["HOME"])
with (home / "calls").open("a") as calls:
    calls.write(json.dumps({"args": sys.argv[1:], "cwd": os.getcwd()}) + "\\n")
many = len((home / "calls").read_text().splitlines())
if (home / "broken").exists() and many > 1:
    sys.exit("usage limit reached")
rows = json.loads(sys.stdin.read().split("The messages:\\n")[1])
second = many > int((home / "first").read_text())
print("Here it is:", json.dumps([
    {"n": r["n"], "label": "asks" if "?" in r["text"] or (second and "Left" in r["text"]) else "report",
     "asks": r["text"].split(". ")[-1] if "?" in r["text"] else ""} for r in rows]))
'''


def later(rows, days, cwd, ident):
    """The same transcript some days later, in another project."""
    moved = json.loads(json.dumps(rows))
    for row in moved:
        t = own_sessions.transcripts.seconds(row["timestamp"]) - START
        row["timestamp"] = stamp(t + days * 86400)
        if "sessionId" in row:
            row |= {"sessionId": ident, "cwd": cwd}
            for part in row["message"]["content"] if isinstance(row["message"]["content"], list) else []:
                if part["type"] == "text":
                    part["text"] += f" ({ident})" if "?" not in part["text"] else ""
        elif row["type"] == "session_meta":
            row["payload"] |= {"cwd": cwd, "id": ident}
    return moved


def lines(path, rows):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text("\n".join(map(json.dumps, rows)))


def invent(home):
    """Claude Code in two projects, Codex in one, OpenCode's database with two."""
    for n in range(6):
        lines(home / f".claude/projects/-work-app/new{n}.jsonl", later(CLAUDE, 40 + n, "/work/app", f"new{n}"))
    lines(home / ".claude/projects/-work-app/old.jsonl", later(CLAUDE, 1, "/work/app", "old"))
    lines(home / ".claude/projects/-work-secret/s.jsonl", later(CLAUDE, 41, "/work/secret", "hidden"))
    lines(home / ".codex/sessions/2027/01/02/rollout-x.jsonl", later(CODEX, 42, "/work/tool", "x1"))
    store = home / ".local/share/opencode"
    store.mkdir(parents=True)
    (store / "auth.json").write_text('{"key": "never-read-this"}')
    with sqlite3.connect(store / "opencode.db") as db:
        db.execute("create table session (id, parent_id, directory)")
        db.execute("create table message (id, session_id, data)")
        db.execute("create table part (id, message_id, data)")
        for ident, where in (("o1", "/work/app"), ("o2", "/work/secret")):
            db.execute("insert into session values (?, null, ?)", (ident, where))
            again = [m | {"info": m["info"] | {"id": m["info"]["id"] + "b", "time": {
                k: v + 60_000 for k, v in m["info"]["time"].items()}}} for m in opencode_messages()]
            for m in opencode_messages() + again:
                key = ident + m["info"]["id"]
                db.execute("insert into message values (?, ?, ?)", (key, ident, json.dumps(m["info"])))
                for p in m["parts"]:
                    text = p | ({"text": f"{p['text']} {ident}"} if "text" in p else {})
                    db.execute("insert into part values (?, ?, ?)", (ident + p["id"] + key, key, json.dumps(text)))
    db.close()


class Kit(unittest.TestCase):
    def setUp(self):
        made = tempfile.TemporaryDirectory(dir="/tmp")
        self.addCleanup(made.cleanup)
        self.home = Path(made.name).resolve() / "home"
        self.home.mkdir()
        invent(self.home)
        (self.home / "first").write_text("1")
        (self.home / "bin").mkdir()
        (self.home / "bin/claude").write_text(READER)
        (self.home / "bin/claude").chmod(0o755)
        self.bench = self.home / "roundup-bench"

    def run_it(self, typed, *more):
        env = {"HOME": str(self.home), "PATH": f"{self.home / 'bin'}:{os.environ['PATH']}", "LANG": "C.UTF-8"}
        done = subprocess.run([sys.executable, "-I", str(HERE / "own_sessions.py"), *more],
                              env=env, input=typed, capture_output=True, text=True)
        self.said = done.stdout + done.stderr
        return done.returncode

    def labels(self, half="sealed"):
        return [(r["label"], r["asks"]) for r in closing.rows(self.bench / half / "labels.jsonl")]

    def whole(self):
        return "".join(p.read_text(errors="replace") for p in self.bench.rglob("*") if p.is_file())

    def test_nothing_is_read_or_copied_before_a_yes(self):
        self.assertNotEqual(self.run_it("n\n"), 0)
        self.assertNotIn("/work/app", self.said)
        self.assertNotEqual(self.run_it("y\n\nn\n"), 0)
        self.assertIn("/work/app", self.said)
        self.assertEqual(list(self.bench.iterdir()), [])

    def number_of(self, project):
        self.run_it("y\n\nn\n")
        return next(line.split()[0] for line in self.said.splitlines() if line.endswith(project))

    def test_a_project_left_out_is_never_copied(self):
        secret = self.number_of("/work/secret")
        self.run_it(f"y\nnonsense\n{secret}\ny\n3\n3\n")
        self.assertIn("Numbers from that list only", self.said)
        kept = {r["id"] for half in ("sealed", "building") for r in closing.rows(self.bench / half / "transcripts.jsonl")}
        self.assertEqual(kept, {"old", "o1", "x1", *(f"new{n}" for n in range(6))})
        self.assertNotIn("hidden", self.whole())
        self.assertNotIn("never-read-this", self.whole())

    def test_the_folder_opens_for_its_owner_only(self):
        self.bench.mkdir(mode=0o755)
        self.run_it("y\n\ny\n3\n3\n")
        for path in (self.bench, *self.bench.rglob("*")):
            self.assertEqual(stat.S_IMODE(path.stat().st_mode) & 0o077, 0, path)

    def test_two_readings_then_the_owner_settles_what_they_disagree_on(self):
        self.run_it("y\n\ny\n1\na\nq\n3\n")
        self.assertIn("about 2 calls", self.said)
        calls = closing.rows(self.home / "calls")
        self.assertEqual(len(calls), 2)
        self.assertEqual(calls[0]["args"][:4], ["-p", "--safe-mode", "--tools", ""])
        self.assertIn("--no-session-persistence", calls[0]["args"])
        self.assertIn("2 of 6", self.said)
        self.assertNotIn("Which test should I fix", self.said)
        self.assertEqual(self.labels(), [])
        self.assertIn("Run this again to go on", self.said)
        self.run_it("r\nb\nr\ns\nr\nr\nr\n3\n")
        self.assertNotIn("\n1 of 6", self.said)
        self.assertEqual(len(closing.rows(self.home / "calls")), 2)
        labels = self.labels()
        self.assertEqual([label for label, _ in labels].count("disputed"), 1)
        self.assertIn(("asks", "Which test should I fix?"), labels)
        self.assertTrue(list((self.bench / "sealed/sessions").glob("*.json")))

    def test_a_reader_that_stops_keeps_what_it_read(self):
        (self.home / "broken").touch()
        self.run_it("y\n\ny\n1\n3\n")
        self.assertIn("usage limit reached", self.said)
        self.assertEqual({r["reader"] for r in closing.rows(self.bench / "sealed/readings.jsonl")}, {1})
        (self.home / "broken").unlink()
        self.run_it("q\n3\n")
        self.assertEqual({r["reader"] for r in closing.rows(self.bench / "sealed/readings.jsonl")}, {1, 2})

    def test_by_hand_calls_no_program(self):
        self.run_it("y\n\ny\n2\n" + "a\n" * 8 + "3\nn\n")
        self.assertFalse((self.home / "calls").exists())
        self.assertIn(("asks", "Which test should I fix?"), self.labels())
        self.assertRegex(self.said, "To play them it still needs|It will play [79] sealed sessions")


class Keys(unittest.TestCase):
    def test_one_key_needs_no_enter_and_an_arrow_is_no_answer(self):
        with tempfile.TemporaryDirectory() as made:
            folder = Path(made)
            closing.add(folder / "pool.jsonl", [
                {"id": n, "agent": "codex", "text": f"\x1b[2J\x1b]0;title\x07Shall I go on with {n}?"} for n in "xy"])
            pid, screen = pty.fork()
            if not pid:
                os.chdir(HERE)
                os.execv(sys.executable, [sys.executable, "-c", f"import closing, pathlib; closing.settle(pathlib.Path({made!r}), True)"])
            said = b""
            for key, until in ((b"\x1b[A", b"1 of 2"), (b"r", b"stop for now"), (b"a", b"2 of 2")):
                deadline = time.time() + 20
                while until not in said and time.time() < deadline:
                    said += os.read(screen, 4096)
                time.sleep(0.3)
                os.write(screen, key)
            os.waitpid(pid, 0)
            os.close(screen)
            self.assertNotIn(b"\x1b[2J", said)
            self.assertNotIn(b"title", said)
            self.assertEqual([r["label"] for r in closing.rows(folder / "settled.jsonl")], ["report", "asks"])

    def test_the_sentence_that_asks(self):
        for text, sentence in (("It fails. Mock it or delete it?\n\nThe log is above.", "Mock it or delete it?"),
                               ("Done.\nTell me the name.", "Tell me the name."), ("Quelle base ? Merci.", "Quelle base ?")):
            self.assertEqual(closing.asking_sentence(text), sentence)


if __name__ == "__main__":
    unittest.main()
