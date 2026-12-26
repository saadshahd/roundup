"""python3 -m unittest: sealed.py against a play.py that spills a session's words everywhere it can."""

import json
import os
import shutil
import signal
import subprocess
import sys
import tempfile
import time
import unittest
from pathlib import Path

import sealed

HERE = Path(__file__).resolve().parent

SPILLS = '''
import json, os, sys, time
from pathlib import Path


def play(session, agent, program, app, app_bin):
    words = json.dumps(session)
    print(words)
    print(words, file=sys.stderr)
    os.system("echo '%s'" % session["id"])
    (Path(os.environ["BENCH_TMP"]) / "left.json").write_text(words)
    does = session["does"]
    with (Path(os.environ["HOME"]) / "goes").open("a") as goes:
        goes.write(does + " " + app_bin + "\\n")
    many = (Path(os.environ["HOME"]) / "goes").read_text().count(does + " " + app_bin)
    if does == "raises":
        raise ValueError(words)
    if does == "hangs":
        time.sleep(60)
    failed = (does == "fails in b" and app_bin.endswith("/b")) or (does == "fails at first" and many < 2)
    mark = {"missed": "working", "late": "working"}.get(does, "needs-you")
    marks = [{"t": 100, "mark": "working"}, {"t": 110.25, "mark": mark}]
    if does == "late":
        marks.append({"t": 113, "mark": "needs-you"})
    return {
        "failure": words if failed else None, "cannot": words if does == "cannot" else None, "end": 130,
        "truth": [{"t": 100, "state": "working", "why": ""}, {"t": 110, "state": "needs-you", "why": words},
                  {"t": 120, "state": "done", "why": ""}],
        "marks": marks + [{"t": 120, "mark": "done"}],
    }
'''


def session(does, n=0):
    return {"id": f"private-session-{does}-{n}".replace(" ", "-"), "source": "own", "does": does,
            "steps": [{"prompt": f"The secret plan of {does} {n} is to rename the harbour"}]}


def spilled(texts, sessions):
    """The words of a session found in what was written, cut in pieces so that a part counts too."""
    found = []
    for one in sessions:
        for said in (one["id"], one["steps"][0]["prompt"]):
            pieces = {said[i:i + 12] for i in range(0, len(said) - 11, 6)}
            found += [piece for piece in pieces for text in texts if piece in text]
    return found


class Sealed(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory(dir="/tmp")
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name)
        self.code, self.work = self.root / "code", self.root / "work"
        for made in (self.code, self.work, self.root / "home", self.root / "set"):
            made.mkdir()
        shutil.copy(HERE / "sealed.py", self.code)
        shutil.copy(HERE / "score.py", self.code)
        (self.code / "play.py").write_text(SPILLS)
        for name, version in (("a", "1.2.3"), ("b", "0.0.0"), ("agent", "9.8.7")):
            self.build(name, version)

    def build(self, name, version):
        (self.root / name).write_text(f"#!/bin/sh\necho {name} {version}\n")
        (self.root / name).chmod(0o755)

    def fill(self, *does):
        self.sessions = [session(d, n) for n, d in enumerate(does)]
        for old in (self.root / "set").glob("*"):
            old.unlink()
        for one in self.sessions:
            (self.root / f"set/{one['id']}.json").write_text(json.dumps(one))

    def command(self, *more, apps="ab"):
        return [sys.executable, "-I", str(self.code / "sealed.py"), str(self.root / "set"),
                "--program", f"prog=claude_code:{self.root / 'agent'}", "--tmp", str(self.work),
                "--out", str(self.root / "out.json"), *more,
                *(part for a in apps for part in ("--app", f"app {a}=x:{self.root / a}"))]

    def env(self):
        return os.environ | {"HOME": str(self.root / "home")}

    def run_it(self, *more, **kw):
        done = subprocess.run(self.command(*more, **kw), env=self.env(), capture_output=True, text=True)
        self.said = done.stdout + done.stderr
        return done.returncode

    def rows(self):
        return json.loads((self.root / "out.json").read_text())["rows"]

    def ledger(self):
        return [json.loads(line) for line in (self.root / "set.ledger.jsonl").read_text().splitlines()]

    def everything_left(self):
        inside = [p for p in self.root.rglob("*") if p.is_file()
                  and not {"set", "code", "home"} & set(p.relative_to(self.root).parts[:1])]
        return [self.said, *map(str, inside), *(p.read_text(errors="replace") for p in inside)]

    def test_only_counts_leave(self):
        self.fill("right", "right", "missed", "late", "right", "raises", "cannot")
        self.assertEqual(self.run_it(), 0, self.said)
        self.assertEqual(spilled(self.everything_left(), self.sessions), [])
        self.assertEqual(list(self.work.iterdir()), [])
        self.assertEqual(self.rows()[0], {
            "program": "prog", "app": "app a", "sessions": 5, "waits": 5, "missed": 1, "late": 1,
            "false_alarms": 0, "other": 1, "delay_middle": 0.25, "delay_worst": 3, "did_not_play": 2,
            "left_out_for_all": 2} | {"other": self.rows()[0]["other"]})

    def test_planted_leaks_are_caught(self):
        whole = (self.code / "sealed.py").read_text()
        planted = {
            "a program's print": ('stderr=subprocess.DEVNULL,\n            text', 'stderr=None,\n            text',
                                  '    os.dup2(nowhere, 2)\n', ''),
            "a file left behind": ('            shutil.rmtree(self.path, ignore_errors=True)\n', '            pass\n'),
            "an error's words": ('return only_numbers(text)', 'raise ValueError(job["session"]["id"])',
                                 '{type(err).__name__}', '{err}'),
            "a session's id in a row": ('"program": program, "app": app,', '"program": program, "app": app, "ids": IDS,',
                                        '    jobs = [', '    global IDS; IDS = [s["id"] for s in sessions]\n    jobs = ['),
        }
        for name, swaps in planted.items():
            with self.subTest(name):
                code = whole
                for old, new in zip(swaps[::2], swaps[1::2]):
                    self.assertIn(old, code)
                    code = code.replace(old, new)
                (self.code / "sealed.py").write_text(code)
                self.fill("right", "right", "missed", "late", "right", "raises")
                self.run_it("--again", "planted")
                self.assertNotEqual(spilled(self.everything_left(), self.sessions), [])
                shutil.rmtree(self.work)
                self.work.mkdir()

    def test_a_result_with_words_in_it_is_no_result(self):
        fine = {"played": True, "cannot": False, "delays": [0.1], **dict.fromkeys(sealed.COUNTS, 0)}
        self.assertEqual(sealed.only_numbers(json.dumps(fine)), fine)
        for bad in (fine | {"id": "x"}, fine | {"waits": "x"}, fine | {"delays": ["x"]}, fine | {"played": "x"}, ["x"]):
            self.assertIsNone(sealed.only_numbers(json.dumps(bad)))

    def test_a_session_that_does_not_play_in_one_app_counts_for_none(self):
        self.fill("right", "right", "right", "right", "right", "missed", "fails in b", "fails at first")
        self.assertEqual(self.run_it(), 0, self.said)
        a, b = self.rows()
        self.assertEqual((a["sessions"], a["did_not_play"], a["left_out_for_all"]), (7, 0, 1))
        self.assertEqual((b["sessions"], b["did_not_play"], b["left_out_for_all"]), (7, 1, 1))
        goes = (self.root / "home/goes").read_text().splitlines()
        self.assertEqual(goes.count(f"fails in b {self.root / 'b'}"), 3)
        self.assertEqual(goes.count(f"fails in b {self.root / 'a'}"), 1)
        self.assertEqual(goes.count(f"fails at first {self.root / 'a'}"), 2)

    def test_a_row_of_few_sessions_is_withheld(self):
        self.fill("right", "missed")
        self.assertEqual(self.run_it(), 0, self.said)
        self.assertEqual((self.rows()[0]["sessions"], self.rows()[0]["waits"], self.rows()[0]["missed"]), (2, None, None))

    def test_a_second_run_needs_a_reason(self):
        self.fill("right")
        self.assertEqual(self.run_it(apps="a"), 0, self.said)
        self.assertNotEqual(self.run_it(apps="ab"), 0)
        self.assertIn("--again", self.said)
        self.assertNotEqual(self.run_it("--again", " ", apps="a"), 0)
        self.assertEqual(self.run_it(apps="b"), 0, self.said)
        self.build("a", "1.2.4")
        self.assertEqual(self.run_it(apps="a"), 0, self.said)
        self.assertEqual(self.run_it("--again", "the machine slept", apps="a"), 0, self.said)
        self.assertEqual([(line["again"], len(line["apps"])) for line in self.ledger()],
                         [(None, 1), (None, 1), (None, 1), ("the machine slept", 1)])
        first = self.ledger()[0]
        self.assertEqual(set(first), {"date", "set", "sessions", "apps", "programs", "again"})
        self.assertRegex(first["date"], r"^\d{4}-\d\d-\d\d$")
        self.assertEqual((first["apps"]["app a"]["version"], first["programs"]["prog"]["version"]), ("1.2.3", "9.8.7"))
        self.fill("right", "right")
        self.assertEqual(self.run_it(apps="a"), 0, self.said)

    def test_a_new_build_with_the_same_empty_version_may_run(self):
        self.fill("right")
        self.assertEqual(self.run_it(apps="b"), 0, self.said)
        self.assertNotEqual(self.run_it(apps="b"), 0)
        (self.root / "b").write_text((self.root / "b").read_text() + "# another commit\n")
        self.assertEqual(self.run_it(apps="b"), 0, self.said)

    def test_a_broken_file_is_not_named(self):
        self.fill("right")
        (self.root / "set/private-session-broken.json").write_text('{"id": "private-session-broken" oops')
        self.assertNotEqual(self.run_it(), 0)
        self.assertEqual(spilled([self.said], [session("broken")]), [])

    def test_a_stopped_run_leaves_nothing_and_counts_as_run(self):
        for how in (signal.SIGTERM, signal.SIGINT, signal.SIGKILL):
            with self.subTest(how):
                self.fill("hangs")
                child = subprocess.Popen(self.command("--again", "test"), env=self.env(), text=True,
                                         stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
                deadline = time.time() + 20
                while not list(self.work.glob("*/left.json")) and time.time() < deadline:
                    time.sleep(0.05)
                child.send_signal(how)
                self.said = child.communicate(timeout=60)[0]
                if how is signal.SIGKILL:
                    self.fill("right")
                    self.run_it("--again", "test")
                running = subprocess.run(["ps", "axeww", "-o", "args="], capture_output=True, text=True).stdout
                self.assertNotIn(str(self.work.resolve()) + "/sl", running)
                self.assertEqual(list(self.work.iterdir()), [])
                self.assertEqual(spilled(self.everything_left(), self.sessions), [])
        self.assertEqual(len(self.ledger()), 4)


if __name__ == "__main__":
    unittest.main()
