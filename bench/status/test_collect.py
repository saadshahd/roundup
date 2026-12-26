"""python3 -m unittest: invented transcripts of each program become the same events, halves and cuts."""

import json
import sqlite3
import tempfile
import unittest
from datetime import datetime
from pathlib import Path

import collect
import transcripts

START = 1_800_000_000


def stamp(t):
    return datetime.fromtimestamp(START + t).astimezone().isoformat()


def claude(kind, t, content, **row):
    message = {"role": kind, "content": content, "id": row.pop("mid", f"m{t}"), "stop_reason": row.pop("stop", None)}
    return {"type": kind, "timestamp": stamp(t), "sessionId": "s1", "message": message, **row}


def use(call, name, **given):
    return [{"type": "tool_use", "id": call, "name": name, "input": given}]


def result(call, text):
    return [{"type": "tool_result", "tool_use_id": call, "content": text}]


REJECTED = "The user doesn't want to proceed with this tool use. The tool use was rejected"

CLAUDE = [
    claude("user", 0, "<command-name>/clear</command-name>"),
    claude("user", 1, "Rename the module"),
    claude("assistant", 3, [{"type": "text", "text": "Looking."}], mid="a"),
    claude("assistant", 4, use("c1", "Bash", command="ls"), mid="a"),
    claude("user", 9, result("c1", "files")),
    claude("assistant", 11, use("c2", "AskUserQuestion", questions=[
        {"question": "Which name?", "options": [{"label": "timer"}, {"label": "clock"}]}])),
    claude("user", 31, result("c2", "User has answered your questions")),
    claude("assistant", 33, [{"type": "text", "text": "Renamed. Which test should I fix?"}], stop="end_turn"),
    claude("user", 300, "<system-reminder>x</system-reminder>the first", permissionMode="default"),
    claude("assistant", 302, use("c3", "Bash", command="rm x")),
    claude("user", 306, result("c3", REJECTED)),
    claude("user", 306, "[Request interrupted by user for tool use]"),
    claude("user", 320, "Leave it then"),
    claude("assistant", 322, [{"type": "text", "text": "Left as it is."}], stop="end_turn"),
]


def codex(t, kind, **payload):
    return {"timestamp": stamp(t), "type": kind, "payload": payload}


CODEX = [
    codex(0, "session_meta", id="x1", source="cli", originator="codex-tui"),
    codex(0, "turn_context", approval_policy="on-request"),
    codex(1, "event_msg", type="user_message", message="Install it"),
    codex(1, "response_item", type="message", role="user", content=[{"type": "input_text", "text": "Install it"}]),
    codex(3, "response_item", type="function_call", call_id="k1", name="exec_command",
          arguments=json.dumps({"cmd": "x", "sandbox_permissions": "require_escalated"})),
    codex(10, "response_item", type="function_call_output", call_id="k1", output="Wall time: 1.0 seconds\nok"),
    codex(12, "response_item", type="function_call", call_id="k2", name="exec_command", arguments='{"cmd": "y"}'),
    codex(13, "event_msg", type="turn_aborted", reason="interrupted"),
    codex(20, "event_msg", type="user_message", message="Go on"),
    codex(22, "response_item", type="message", role="assistant", content=[{"type": "output_text", "text": "Done."}]),
    codex(22, "event_msg", type="task_complete"),
]


def part(at, **more):
    return {"id": f"p{at}", **more}


def opencode_messages(question_error=None):
    ms = lambda t: (START + t) * 1000
    state = {"status": "error" if question_error else "completed", "time": {"start": ms(3), "end": ms(9)},
             "input": {"questions": [{"question": "Which?", "options": [{"label": "a"}, {"label": "b"}]}]}}
    if question_error:
        state["error"] = question_error
    return [
        {"info": {"id": "m1", "role": "user", "time": {"created": ms(1)}}, "parts": [part(1, type="text", text="Pick")]},
        {"info": {"id": "m2", "role": "assistant", "finish": "tool-calls", "time": {"created": ms(1), "completed": ms(9)}},
         "parts": [part(2, type="tool", tool="question", callID="q", state=state)]},
        {"info": {"id": "m3", "role": "assistant", "finish": "stop", "time": {"created": ms(9), "completed": ms(12)}},
         "parts": [part(3, type="text", text="Picked a.", time={"start": ms(10), "end": ms(12)})]},
    ]


class Fixture(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name)

    def lines(self, name, rows):
        path = self.root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text("\n".join(map(json.dumps, rows)))
        return path

    def session(self, name, rows):
        return transcripts.read([self.lines(name, rows)])[0] | {"person": "p", "source": "s"}


def kinds(session):
    return [e["ev"] for e in session["events"]]


def dialogs(session):
    return [t["dialog"] for e in session["events"] if e["ev"] == "reply" for t in e["tools"] if t.get("dialog")]


class Transcripts(Fixture):
    def test_claude_code(self):
        session = self.session("c.jsonl", CLAUDE)
        session["events"] = collect.settled(session["events"])
        self.assertEqual(kinds(session), ["prompt", "reply", "tool_end", "reply", "tool_end", "reply",
                                          "prompt", "reply", "tool_end", "prompt", "reply"])
        self.assertEqual(dialogs(session), ["question", "permission"])
        self.assertEqual(session["events"][6]["text"], "the first")

    def test_a_refusal_where_nothing_asks_is_no_dialog(self):
        rows = [r | {"permissionMode": "bypassPermissions"} for r in CLAUDE]
        self.assertEqual(dialogs(self.session("c.jsonl", rows)), ["question"])

    def test_codex_counts_the_time_beyond_the_command_as_the_wait(self):
        session = self.session("r.jsonl", CODEX)
        self.assertEqual(kinds(session), ["prompt", "reply", "tool_end", "reply", "stop", "prompt", "reply"])
        self.assertEqual(session["events"][1]["tools"][0]["waited"], 6.0)
        self.assertTrue(session["events"][-1]["ends"])

    def test_codex_that_never_asks_has_no_dialog(self):
        rows = [r if r["type"] != "turn_context" else codex(0, "turn_context", approval_policy="never") for r in CODEX]
        self.assertEqual(dialogs(self.session("r.jsonl", rows)), [])

    def test_codex_plan_is_a_dialog_not_a_closing_message(self):
        for reply, outcome, after in (("Implement the plan.", "ok", ["reply"]), ("Smaller", "denied", ["prompt", "reply"])):
            plan = "Read it.\n<proposed_plan>\n# Rename\n</proposed_plan>"
            rows = CODEX[:1] + [
                codex(1, "event_msg", type="user_message", message="# Context from my IDE\n## My request for Codex:\nPlan it"),
                codex(5, "response_item", type="message", role="assistant", content=[{"type": "output_text", "text": plan}]),
                codex(5, "event_msg", type="task_complete"),
                codex(15, "event_msg", type="user_message", message=reply), *CODEX[-2:]]
            events = self.session("r.jsonl", rows)["events"]
            self.assertEqual(events[0]["text"], "Plan it")
            self.assertEqual(kinds({"events": events}), ["prompt", "reply", "tool_end", *after])
            self.assertEqual((events[1]["tools"][0]["text"], events[2]["outcome"]), ("# Rename", outcome))

    def test_opencode_reads_the_same_from_export_folder_and_database(self):
        messages = opencode_messages()
        export = self.root / "one/export.json"
        export.parent.mkdir()
        export.write_text(json.dumps({"info": {"id": "ses_1"}, "messages": messages}))
        store = self.root / "two/storage"
        for path, value in [("session/p/ses_1.json", {"id": "ses_1"})] + [
            row for m in messages for row in
            [(f"message/ses_1/{m['info']['id']}.json", m["info"])]
            + [(f"part/{m['info']['id']}/{p['id']}.json", p) for p in m["parts"]]
        ]:
            (store / path).parent.mkdir(parents=True, exist_ok=True)
            (store / path).write_text(json.dumps(value))
        (self.root / "three").mkdir()
        db = sqlite3.connect(self.root / "three/opencode.db")
        db.execute("create table session (id, parent_id)")
        db.execute("create table message (id, session_id, data)")
        db.execute("create table part (id, message_id, data)")
        db.execute("insert into session values ('ses_1', null)")
        for m in messages:
            db.execute("insert into message values (?, 'ses_1', ?)", (m["info"]["id"], json.dumps(m["info"])))
            for p in m["parts"]:
                db.execute("insert into part values (?, ?, ?)", (p["id"], m["info"]["id"], json.dumps(p)))
        db.commit()
        db.close()
        read = [transcripts.read([self.root / name]) for name in ("one", "two", "three")]
        self.assertEqual(kinds(read[0][0]), ["prompt", "reply", "tool_end", "reply"])
        self.assertEqual(dialogs(read[0][0]), ["question"])
        self.assertEqual(read[0], read[1])
        self.assertEqual(read[0], read[2])

    def test_opencode_dismissed_question_is_denied(self):
        self.lines("e.json", [{"info": {"id": "s"}, "messages": opencode_messages("The user dismissed this question")}])
        self.assertEqual(transcripts.read([self.root])[0]["events"][2]["outcome"], "denied")


class Collect(Fixture):
    def test_a_script_is_no_person(self):
        session = self.session("c.jsonl", CLAUDE)
        self.assertTrue(collect.person_in_loop(session))
        run = self.session("d.jsonl", [r | {"entrypoint": "sdk-cli"} for r in CLAUDE])
        self.assertFalse(collect.person_in_loop(run))
        self.assertEqual(collect.real([session | {"id": n, "events": [
            session["events"][1] | {"text": "Solve the task in this folder and write the answer down"}] + session["events"][2:]}
            for n in range(4)]), [])

    def test_the_latest_days_are_sealed(self):
        old, new = ({"events": [{"t": START + d * 86400}]} for d in (0, 14))
        self.assertEqual(collect.halves([old, new], 14), ([old], [new]))

    def test_no_person_gives_more_than_a_fifth(self):
        rows, sessions = [], []
        for person, many in (("a", 60), ("b", 4), ("c", 4), ("d", 4), ("e", 4)):
            sessions.append({"id": person, "events": []})
            rows += [{"id": f"{person}{n}", "person": person, "agent": "codex", "session": person, "at": n} for n in range(many)]
        chosen = [r["person"] for r in collect.pool(rows, sessions, 20)]
        self.assertEqual({p: chosen.count(p) for p in "abcde"}, dict.fromkeys("abcde", 4))

    def test_one_person_alone_may_give_all(self):
        rows = [{"id": str(n), "person": "owner", "agent": "codex", "session": "s", "at": n} for n in range(30)]
        self.assertEqual(len(collect.pool(rows, [{"id": "s", "events": []}], 20)), 20)
        pieces = [{"id": str(n), "person": "owner", "agent": "codex", "steps": []} for n in range(30)]
        self.assertEqual(len(collect.choose(pieces, 20)), 20)

    def test_real_sessions_stay_outside_a_repo(self):
        (self.root / ".git").mkdir()
        with self.assertRaises(SystemExit):
            collect.outside_repo(self.root / "out")

    def cut(self, first="asks"):
        session = self.session("c.jsonl", CLAUDE)
        session["events"] = collect.settled(session["events"])
        ends = [at for at, _ in collect.closings(session["events"])]
        said = ({"label": first, "asks": "Which test should I fix?"}, {"label": "report", "asks": ""})
        return collect.cuts(session, {(session["id"], at): label for at, label in zip(ends, said)})

    def test_a_cut_keeps_the_waits_and_caps_the_gaps(self):
        steps = [s for piece in self.cut() for s in piece]
        self.assertEqual([(s["dialog"], s["answer"]) for s in steps if "dialog" in s],
                         [("question", "answer"), ("permission", "deny")])
        self.assertEqual([s["model"]["asks"] for s in steps if s.get("model", {}).get("asks")], ["Which test should I fix?"])
        self.assertEqual(steps[1]["model"]["tools"], [{"tool": "shell", "seconds": 5.0}])
        self.assertEqual(max(s.get("after", 0) for s in steps), 10.0)
        self.assertTrue(all(collect.play_time(piece) <= 60 for piece in self.cut()))

    def test_a_disputed_closing_message_is_never_played(self):
        texts = [s["model"].get("text") for piece in self.cut("disputed") for s in piece if "model" in s]
        self.assertNotIn("Renamed. Which test should I fix?", texts)


if __name__ == "__main__":
    unittest.main()
