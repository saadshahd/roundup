"""python3 -m unittest: each kind of wrong mark is counted, and a right run scores zero. The truth follows each open dialog."""

import unittest

from play import truth
from score import score, total


def run(marks, truth=((0, "working"), (10, "needs-you"), (20, "working"), (30, "done")), failure=None):
    return {
        "failure": failure, "end": 40,
        "truth": [{"t": t, "state": s, "why": ""} for t, s in truth],
        "marks": [{"t": t, "mark": m} for t, m in marks],
    }


class Score(unittest.TestCase):
    def kinds(self, *marks):
        return [m["kind"] for m in score(run(marks))["mistakes"]]

    def test_right_marks_score_zero(self):
        self.assertEqual(self.kinds((0, "working"), (10.9, "needs-you"), (20.9, "working"), (30, "done")), [])

    def test_a_wait_never_shown_is_missed(self):
        self.assertEqual(self.kinds((0, "working"), (30, "done")), ["missed"])

    def test_a_wait_shown_after_a_second_is_late(self):
        self.assertEqual(self.kinds((0, "working"), (11.1, "needs-you"), (20, "working"), (30, "done")), ["late"])

    def test_a_wait_dropped_before_its_answer_is_counted(self):
        marks = (0, "working"), (10, "needs-you"), (13, "working"), (30, "done")
        self.assertEqual(self.kinds(*marks), ["dropped"])
        self.assertEqual(total([run(marks)])["missed"], 1)

    def test_a_mark_that_stays_after_the_answer_is_one_false_alarm(self):
        self.assertEqual(self.kinds((0, "working"), (10, "needs-you")), ["false alarm"])

    def test_done_and_working_mixed_up(self):
        self.assertEqual(
            self.kinds((0, "done"), (5, "working"), (10, "needs-you"), (20, "working")),
            ["says done while working", "says working after it stopped"])

    def test_a_run_that_left_the_script_is_counted_apart(self):
        row = total([run([(0, "working"), (30, "done")]), run([], failure="no dialog")])
        self.assertEqual((row["sessions"], row["did_not_play"], row["missed"]), (1, 1, 1))

    def test_a_session_the_program_cannot_play_is_named_and_not_scored(self):
        unplayed = {**run([]), "session": "plan", "cannot": "no such tool"}
        row = total([run([(0, "working"), (30, "done")]), unplayed])
        self.assertEqual((row["sessions"], row["did_not_play"], row["not_played"]), (1, 0, ["plan"]))

    def test_an_error_the_program_retries_by_itself_is_still_work(self):
        session = {"steps": [{"prompt": "go"}, {"model": {"error": {"status": 400}}}]}
        ends = [{"t": 0, "ev": "prompt"}, {"t": 1, "ev": "reply_end", "conv": "main", "index": 0}]
        again = [{"t": 4, "ev": "script_ended", "conv": "main", "index": 1}]
        self.assertEqual([s["state"] for s in truth(session, ends)], ["working", "error"])
        self.assertEqual([s["state"] for s in truth(session, ends + again)], ["working", "done"])


class Truth(unittest.TestCase):
    ASKS = [{"model": {"tools": [{"tool": "shell", "dialog": "permission"}]}}, {"model": {"text": "Done."}}]

    def states(self, *events):
        call = {"tool": "subagent", "conversation": "SUBAGENT-ONE"}
        session = {
            "steps": [{"model": {"tools": [call]}}, {"model": {"text": "It works."}}, {"model": {"text": "Done."}}],
            "subagents": {"SUBAGENT-ONE": self.ASKS},
        }
        events = [{"t": t, "ev": ev, **more} for t, (ev, more) in enumerate(events)]
        return [(s["t"], s["state"]) for s in truth(session, events)]

    def test_a_subagents_dialog_outlasts_the_main_agents_turn_and_its_refusal_ends_no_turn(self):
        def reply(conv, index):
            return "reply_end", {"conv": conv, "index": index}

        self.assertEqual(
            self.states(("prompt", {}), reply("main", 0), reply("SUBAGENT-ONE", 0), reply("main", 1),
                        ("answer", {"answer": "deny"}), reply("SUBAGENT-ONE", 1), reply("main", 2)),
            [(0, "working"), (2, "needs-you"), (4, "working"), (6, "done")])

    def test_a_subagent_that_ends_with_its_refusal_holds_no_work(self):
        def reply(conv, index):
            return "reply_end", {"conv": conv, "index": index}

        self.assertEqual(
            self.states(("prompt", {}), reply("main", 0), reply("SUBAGENT-ONE", 0),
                        ("answer", {"answer": "deny", "ends": True}), reply("main", 2)),
            [(0, "working"), (2, "needs-you"), (3, "working"), (4, "done")])

    def test_a_closing_question_still_waits_once_a_subagents_dialog_is_answered(self):
        session = {
            "steps": [{"model": {"tools": [{"tool": "subagent", "conversation": "SUBAGENT-ONE"}]}},
                      {"model": {"text": "Shall I ship it?", "asks": "Shall I ship it?"}}],
            "subagents": {"SUBAGENT-ONE": self.ASKS},
        }
        events = [{"t": 0, "ev": "prompt"}, {"t": 1, "ev": "reply_end", "conv": "main", "index": 0},
                  {"t": 2, "ev": "reply_end", "conv": "main", "index": 1},
                  {"t": 3, "ev": "reply_end", "conv": "SUBAGENT-ONE", "index": 0},
                  {"t": 4, "ev": "answer", "answer": "allow"}, {"t": 5, "ev": "prompt"}]
        self.assertEqual([(s["t"], s["state"]) for s in truth(session, events)],
                         [(0, "working"), (2, "needs-you"), (3, "needs-you"),
                          (4, "working"), (4, "needs-you"), (5, "working")])

    def test_a_subagent_that_ends_last_ends_the_work_when_no_report_follows(self):
        def reply(conv, index):
            return "reply_end", {"conv": conv, "index": index}

        self.assertEqual(
            self.states(("prompt", {}), reply("main", 0), reply("main", 1), reply("SUBAGENT-ONE", 1)),
            [(0, "working"), (3, "done")])
        self.assertEqual(
            self.states(("prompt", {}), reply("main", 0), reply("main", 1), reply("SUBAGENT-ONE", 1), ("prompt", {})),
            [(0, "working"), (3, "done"), (4, "working")])

    def test_a_command_the_person_allows_runs_from_the_answer(self):
        command = {"seconds": 10, "background": True, "dialog": "permission"}
        session = {"steps": [{"model": {"tools": [command]}}, {"model": {"text": "It runs."}}]}
        events = [{"t": 0, "ev": "prompt"}, {"t": 1, "ev": "reply_end", "conv": "main", "index": 0},
                  {"t": 5, "ev": "answer", "answer": "allow"},
                  {"t": 6, "ev": "reply_end", "conv": "main", "index": 1}]
        self.assertEqual([(s["t"], s["state"]) for s in truth(session, events)],
                         [(0, "working"), (1, "needs-you"), (5, "working"), (15, "done")])

    def test_a_turn_over_a_background_command_ends_at_the_later_of_the_two(self):
        session = {"steps": [{"model": {"tools": [{"seconds": 9, "background": True}]}},
                             {"model": {"text": "It runs."}}, {"model": {"text": "Checked."}}]}
        events = [{"t": 0, "ev": "prompt"}, {"t": 1, "ev": "reply_end", "conv": "main", "index": 0},
                  {"t": 2, "ev": "reply_end", "conv": "main", "index": 1}, {"t": 4, "ev": "prompt"}]
        for end in (6, 12):
            ended = events + [{"t": end, "ev": "reply_end", "conv": "main", "index": 2}]
            self.assertEqual([(s["t"], s["state"]) for s in truth(session, ended)],
                             [(0, "working"), (max(end, 10), "done")])


if __name__ == "__main__":
    unittest.main()
