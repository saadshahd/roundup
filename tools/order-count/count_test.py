"""The real-use counter, over databases built by the repo's own migrations and transcript lines in
the shape Claude Code writes (crates/agents/tests/fixtures/inbox)."""

import contextlib
import io
import json
import os
import pathlib
import sqlite3
import tempfile
import unittest
from unittest import mock

import count

CRATES = pathlib.Path(__file__).resolve().parents[2] / "crates"
HEAD = (
    "storage/migrations/001 agents/migrations/003 storage/migrations/003 agents/migrations/004 "
    "storage/migrations/005 pads/migrations/002 storage/migrations/006 agents/migrations/005 "
    "messages/migrations/002 messages/migrations/003"
).split()
MIGRATIONS = [CRATES / name / "up.sql" for name in HEAD] + sorted(
    (CRATES / "storage/migrations/project").glob("*.sql")
)
USER = {"kind": "user", "id": "you"}
DAEMON = {"kind": "ext", "id": "rupd"}
SECRET = "blue heron at dawn"
SESSION = "4c5d7677-0000-4000-8000-00000000000a"
OTHER = "4c5d7677-0000-4000-8000-00000000000b"
NOW = 1_790_000_000_000
START = NOW - 48 * count.HOUR


def schema():
    db = sqlite3.connect(":memory:")
    for path in MIGRATIONS:
        db.executescript(path.read_text())
    db.execute(f"PRAGMA user_version = {len(MIGRATIONS)}")
    return db


def iso(at):
    moment = count.datetime.datetime.fromtimestamp(
        at / 1000, count.datetime.timezone.utc
    )
    return moment.isoformat(timespec="milliseconds").replace("+00:00", "Z")


def typed(text, at, uuid):
    return {
        "type": "user",
        "isSidechain": False,
        "message": {"role": "user", "content": text},
        "uuid": uuid,
        "timestamp": iso(at),
    }


def framed(text):
    return (
        '<cross-session-message from="uds:/tmp/r/rupd" from-name="you" from-mode="default">\n'
        f"{text}\n</cross-session-message>"
    )


def turn(number, text, at, uuid):
    return {
        **typed("Another Claude session sent a message:\n" + framed(text), at, uuid),
        "isMeta": True,
        "origin": {"kind": "peer", "msg_id": f"00000000-0000-4000-8000-{number:012x}"},
    }


def mid_turn(number, text, at, uuid):
    return {
        "type": "attachment",
        "isSidechain": False,
        "attachment": {
            "type": "queued_command",
            "prompt": framed(text),
            "source_uuid": "arrival-" + uuid,
            "origin": {
                "kind": "peer",
                "msg_id": f"00000000-0000-4000-8000-{number:012x}",
            },
        },
        "uuid": uuid,
        "timestamp": iso(at),
    }


class Counts(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.schema = schema()

    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.data = os.path.join(folder.name, "Application Support", "data")
        self.claude = os.path.join(folder.name, "claude")
        self.bucket = os.path.join(self.claude, "projects", "-Users-me-secret")
        os.makedirs(self.bucket)
        self.db = self.project("secret-0011223344556677")
        self.agent(7, SESSION)

    def project(self, name):
        folder = os.path.join(self.data, "projects", name)
        os.makedirs(folder)
        db = sqlite3.connect(os.path.join(folder, "project.db"), isolation_level=None)
        self.addCleanup(db.close)
        self.schema.backup(db)
        db.execute("PRAGMA journal_mode = WAL")
        return db

    def agent(self, number, session, engine=None):
        self.db.execute(
            "INSERT INTO nodes(id, kind, name, ord, conversation_id, engine) "
            "VALUES (?, 'agent', ?, ?, ?, ?)",
            (number, SECRET, number, session, engine),
        )

    def message(
        self,
        number,
        body,
        status="delivered",
        reason=None,
        to="7",
        sender=USER,
        db=None,
    ):
        (db or self.db).execute(
            "INSERT INTO messages(id, from_actor, to_id, kind, body, status, reason, at) "
            "VALUES (?, ?, ?, 'note', ?, ?, ?, ?)",
            (
                number,
                json.dumps(sender),
                to,
                body,
                status,
                reason,
                START + number * 1000,
            ),
        )

    def first_prompt(self, text, attempts=1, agent=7):
        self.db.execute(
            'UPDATE nodes SET work = \'{"kind":"ask"}\' WHERE id = ?', (agent,)
        )
        revision = self.db.execute(
            "SELECT max(revision) FROM instruction_revisions"
        ).fetchone()[0]
        for attempt in range(1, attempts + 1):
            self.db.execute(
                "INSERT INTO instruction_deliveries(revision, attempt, text, state, first, started) "
                "VALUES (?, ?, ?, 'submitted', 1, ?)",
                (revision, str(attempt), text, START),
            )

    def transcript(self, session, *lines):
        with open(os.path.join(self.bucket, session + ".jsonl"), "w") as out:
            for line in lines:
                out.write((line if isinstance(line, str) else json.dumps(line)) + "\n")

    def count(self, **options):
        report, orders = count.count(
            self.data, self.claude, START - 1, NOW + 1, NOW, **options
        )
        parts = (
            "taken_once",
            "repeated",
            "lost",
            "dropped_openly",
            "ambiguous",
            "not_counted",
        )
        self.assertEqual(report["orders"], sum(report[part] for part in parts))
        self.orders = orders
        return report

    def test_oct1a_each_order_taken_once_is_clean(self):
        self.first_prompt("build it\n\n[report hint]")
        self.message(1, "look")
        self.message(2, "again")
        self.transcript(
            SESSION,
            typed("build it\n\n[report hint]", START + 10, "u0"),
            turn(1, "look", START + 2000, "u1"),
            mid_turn(2, "again", START + 3000, "u2"),
            '{"type":"user","mess',
        )
        with open(os.path.join(self.bucket, SESSION + ".jsonl"), "rb+") as out:
            out.truncate(out.seek(0, os.SEEK_END) - 1)

        report = self.count()

        self.assertEqual((report["orders"], report["taken_once"]), (3, 3))
        self.assertEqual(report["lines_unreadable"], 0)

    def test_oct1b_an_order_with_one_number_in_two_turns_is_repeated(self):
        self.message(1, "look")
        self.transcript(
            SESSION,
            turn(1, "look", START + 2000, "u1"),
            turn(1, "look", START + 40000, "u2"),
        )

        self.assertEqual(self.count()["repeated_by"], {"by_number": 1})

    def test_oct1b_a_first_prompt_typed_and_also_sent_as_a_message_is_one_repeated_order(
        self,
    ):
        self.first_prompt("build it")
        self.message(
            1, "build it" + count.CONTEXT_START + "x\n</roundup-context>", sender=DAEMON
        )
        self.transcript(
            SESSION,
            typed("build it", START + 1500, "u1"),
            turn(
                1,
                "build it" + count.CONTEXT_START + "x\n</roundup-context>",
                START + 2000,
                "u2",
            ),
        )

        report = self.count()

        self.assertEqual((report["orders"], report["repeated"]), (1, 1))

    def test_oct1b_a_typed_first_prompt_given_twice_is_repeated_unless_a_restart_gave_it_again(
        self,
    ):
        lines = [
            typed("build it", START + 10, "u1"),
            typed("build it", START + 90000, "u2"),
        ]
        self.transcript(SESSION, *lines)
        self.first_prompt("build it")
        self.assertEqual(self.count()["repeated_by"], {"by_words": 1})

        self.db.execute("DELETE FROM instruction_deliveries")
        self.first_prompt("build it", attempts=2)
        self.assertEqual(self.count()["ambiguous_by"], {"given_again_on_restart": 1})

    def test_oct1c_an_order_marked_delivered_without_a_line_is_lost_once_its_agent_worked_on(
        self,
    ):
        self.message(1, "look")
        self.message(2, "hello")
        self.transcript(SESSION, typed("hi", START - 5000, "u0"))
        self.assertEqual(self.count()["ambiguous_by"], {"receiver_stopped": 2})

        self.transcript(SESSION, turn(2, "hello", START + 5000, "u1"))
        report = self.count()
        self.assertEqual(report["lost_by"], {"marked_delivered": 1})
        self.assertEqual(report["taken_once"], 1)

    def test_oct1c_a_waiting_order_is_lost_only_after_its_agent_started_later_turns(
        self,
    ):
        self.message(1, "look", status="pending")
        later = START + 3 * count.HOUR
        soon = START + count.HOUR // 2
        self.transcript(
            SESSION,
            typed("x", soon, "s1"),
            typed("y", soon, "s2"),
            typed("a", later, "u1"),
        )
        self.assertEqual(self.count()["ambiguous_by"], {"still_waiting": 1})

        self.transcript(SESSION, typed("a", later, "u1"), typed("b", later + 9, "u2"))
        self.assertEqual(self.count()["lost_by"], {"never_delivered": 1})

    def test_oct1a_a_copy_in_a_resumed_transcript_is_not_a_second_take(self):
        self.message(1, "look")
        self.message(2, "build it")
        self.agent(8, OTHER)
        original = turn(1, "look", START + 2000, "u1")
        self.transcript(SESSION, original, turn(2, "build it", START + 3000, "u2"))
        self.transcript(
            "00000000-0000-4000-8000-00000000000c",
            turn(1, "look", START + 2500, "u1"),
            turn(2, "build it", START + 3000, "new"),
        )

        report = self.count()

        self.assertEqual((report["taken_once"], report["copied_lines_skipped"]), (2, 2))

    def test_oct1a_a_copy_read_before_its_original_keeps_the_order_with_its_agent(self):
        copy = "00000000-0000-4000-8000-00000000000c"
        self.agent(8, copy)
        self.message(1, "look")
        original = turn(1, "look", START + 2000, "u1")
        self.transcript(SESSION, original)
        self.transcript(copy, original)

        self.assertEqual(self.count()["taken_once"], 1)

    def test_oct1d_an_order_dropped_openly_is_not_lost_and_keeps_its_reason(self):
        self.message(1, "a", status="dropped", reason="removed")
        self.message(2, "b", reason=count.SAME_AS_PREVIOUS)
        self.message(3, "c", status="dropped", reason=SECRET)
        self.transcript(SESSION, typed("on", START + 9000, "u1"))

        report = self.count()

        self.assertEqual(report["lost"], 0)
        self.assertEqual(
            report["dropped_by"],
            {"other": 1, "removed_by_user": 1, "same_as_previous": 1},
        )

    def test_oct1e_a_missing_order_is_unclear_when_a_transcript_is_damaged_or_gone(
        self,
    ):
        self.message(1, "look")
        self.transcript(
            SESSION, '{"type":"user","mess', typed("on", START + 9000, "u1")
        )
        report = self.count()
        self.assertEqual(report["ambiguous_by"], {"transcript_unreadable": 1})
        self.assertEqual(report["lines_unreadable"], 1)

        os.unlink(os.path.join(self.bucket, SESSION + ".jsonl"))
        os.symlink("/nonexistent/x", os.path.join(self.bucket, SESSION + ".jsonl"))
        report = self.count()
        self.assertEqual(report["ambiguous_by"], {"transcript_unreadable": 1})
        self.assertEqual(report["files_unreadable"], 1)

        os.unlink(os.path.join(self.bucket, SESSION + ".jsonl"))
        self.assertEqual(self.count()["ambiguous_by"], {"transcript_missing": 1})

    def test_oct1a_one_number_in_two_projects_goes_to_the_one_whose_agent_took_it(self):
        other = self.project("other-0011223344556677")
        other.execute(
            "INSERT INTO nodes(id, kind, name, ord, conversation_id) VALUES (7, 'agent', 'x', 1, ?)",
            (OTHER,),
        )
        self.message(1, "continue")
        self.message(1, "continue", db=other)
        self.transcript(SESSION, turn(1, "continue", START + 2000, "u1"))
        self.transcript(OTHER, turn(1, "continue", START + 2100, "u2"))

        self.assertEqual(self.count()["taken_once"], 2)

    def test_oct1e_an_urgent_message_is_found_in_the_hook_line_that_carried_it(self):
        self.message(1, "stop")
        self.message(2, "stop now")
        self.db.execute("INSERT INTO message_urgent VALUES (1), (2)")
        hook = {
            "type": "attachment",
            "attachment": {
                "type": "hook_additional_context",
                "content": ["Urgent Message 1 from you: stop"],
            },
            "uuid": "u1",
            "timestamp": iso(START + 2000),
        }
        self.transcript(SESSION, hook, typed("on", START + 9000, "u2"))

        report = self.count()

        self.assertEqual(report["taken_once"], 1)
        self.assertEqual(report["ambiguous_by"], {"urgent_without_line": 1})

    def test_oct1e_a_line_that_only_shares_a_number_or_sits_with_another_agent_is_unclear(
        self,
    ):
        self.agent(8, OTHER)
        self.message(1, "look")
        self.message(2, "build it")
        self.transcript(SESSION, turn(1, "something else", START + 2000, "u1"))
        self.transcript(OTHER, turn(2, "build it", START + 3000, "u2"))

        self.assertEqual(
            self.count()["ambiguous_by"],
            {"in_another_agents_session": 1, "text_differs": 1},
        )

    def test_oct1e_a_digest_is_matched_by_number_since_its_words_change_on_the_way(
        self,
    ):
        self.message(1, "[digest] a, b", sender=DAEMON)
        self.message(2, "[digest] b", sender=DAEMON)
        self.db.execute(
            """UPDATE messages SET payload = '{"Digest":{"entries":[],"stands_for":1}}'"""
        )
        self.transcript(SESSION, turn(1, "[digest] a", START + 2000, "u1"))

        report = self.count()

        self.assertEqual(report["taken_once"], 1)
        self.assertEqual(report["ambiguous_by"], {"digest_without_line": 1})

    def test_oct1a_an_order_is_found_in_a_session_the_daemon_no_longer_names(self):
        self.agent(8, None)
        self.first_prompt("build it")
        self.message(1, "look", to="8")
        self.message(2, "again", to="8")
        self.message(3, "stop", to="9")
        self.transcript(SESSION, typed("on", START + 9000, "u0"))
        self.transcript("gone", typed("build it", START + 1000, "u1"))
        self.transcript(
            OTHER, turn(1, "look", START + 2000, "u2"), typed("on", START + 9000, "u3")
        )

        report = self.count()

        self.assertEqual(report["taken_once"], 2)
        self.assertEqual(report["lost_by"], {"marked_delivered": 1})
        self.assertEqual(report["ambiguous_by"], {"receiver_removed": 1})

    def test_oct1b_messages_typed_for_an_agent_without_an_inbox_are_found_by_their_words(
        self,
    ):
        self.message(1, "look here")
        self.message(2, "and there")
        both = "[from you]\nlook here\n\n[from you]\nand there"
        self.transcript(
            SESSION,
            typed(both, START + 3000, "u1"),
            typed("[from you, resent]\nand there", START + 99000, "u2"),
        )

        report = self.count()

        self.assertEqual(
            (report["taken_once"], report["repeated_by"]), (1, {"by_words": 1})
        )

    def test_oct1e_an_agent_on_another_engine_is_not_counted(self):
        self.agent(8, None, engine="codex")
        self.message(1, "look", to="8")

        self.assertEqual(self.count()["not_counted_by"], {"codex": 1})

    def test_oct1f_the_report_holds_no_text_name_path_or_id(self):
        self.message(1, SECRET, sender={"kind": "agent", "id": SECRET})
        self.message(2, SECRET)
        self.message(3, "gone")
        self.transcript(
            SESSION,
            turn(1, SECRET, START + 2000, "u1"),
            turn(1, SECRET, START + 9000, "u2"),
        )
        out = io.StringIO()
        places = {"ROUNDUP_DATA_DIR": self.data, "CLAUDE_CONFIG_DIR": self.claude}
        with (
            mock.patch.dict(os.environ, places),
            contextlib.redirect_stdout(out),
            mock.patch("count.time.time", return_value=NOW / 1000),
        ):
            self.assertEqual(count.main(["--by-week", "--since", iso(START)[:10]]), 0)

        report = json.loads(out.getvalue().splitlines()[-1])
        self.assertEqual((report["repeated"], report["lost"]), (1, 2))
        self.assertEqual(sum(week["orders"] for week in report["weeks"].values()), 3)
        for private in (SECRET, "secret", SESSION, self.data, self.claude):
            self.assertNotIn(private, out.getvalue())

        self.count()
        explained = count.explain(self.orders)
        self.assertIn("Do not paste", explained.splitlines()[0])
        self.assertIn(os.path.join(self.bucket, SESSION + ".jsonl") + ":2", explained)

    def test_oct1g_a_schema_it_cannot_read_stops_with_its_reason(self):
        self.db.execute(f"PRAGMA user_version = {count.OLDEST_SCHEMA - 1}")
        with self.assertRaisesRegex(
            count.Stop, f"has schema {count.OLDEST_SCHEMA - 1}"
        ):
            self.count()

        self.db.execute(f"PRAGMA user_version = {len(MIGRATIONS)}")
        self.db.execute("DROP TABLE message_urgent")
        with self.assertRaisesRegex(count.Stop, "has no message_urgent"):
            self.count()

    def test_oct1g_reading_leaves_the_data_folder_as_it_was_whether_or_not_it_is_in_use(
        self,
    ):
        self.message(1, "look")
        self.transcript(SESSION, turn(1, "look", START + 2000, "u1"))
        folder = pathlib.Path(self.data, "projects", "secret-0011223344556677")

        def contents():
            return {
                path.name: path.read_bytes()
                for path in folder.iterdir()
                if "-shm" not in path.name
            }

        in_use = contents()
        self.assertIn("project.db-wal", in_use)
        self.assertEqual(self.count()["taken_once"], 1)
        self.assertEqual(contents(), in_use)

        self.db.close()
        closed = contents()
        self.assertEqual(self.count()["taken_once"], 1)
        self.assertEqual(contents(), closed)
        self.assertEqual([path.name for path in folder.iterdir()], ["project.db"])


if __name__ == "__main__":
    unittest.main()
