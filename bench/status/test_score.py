"""python3 -m unittest: each kind of wrong mark is counted, and a right run scores zero."""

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

    def test_a_mark_that_stays_after_the_answer_is_one_false_alarm(self):
        self.assertEqual(self.kinds((0, "working"), (10, "needs-you")), ["false alarm"])

    def test_done_and_working_mixed_up(self):
        self.assertEqual(
            self.kinds((0, "done"), (5, "working"), (10, "needs-you"), (20, "working")),
            ["says done while working", "says working after it stopped"])

    def test_a_run_that_left_the_script_is_counted_apart(self):
        row = total([run([(0, "working"), (30, "done")]), run([], failure="no dialog")])
        self.assertEqual((row["sessions"], row["did_not_play"], row["missed"]), (1, 1, 1))

    def test_an_error_the_program_retries_by_itself_is_still_work(self):
        session = {"steps": [{"prompt": "go"}, {"model": {"error": {"status": 400}}}]}
        ends = [{"t": 0, "ev": "prompt"}, {"t": 1, "ev": "reply_end", "conv": "main", "index": 0}]
        again = [{"t": 4, "ev": "script_ended", "conv": "main", "index": 1}]
        self.assertEqual([s["state"] for s in truth(session, ends)], ["working", "error"])
        self.assertEqual([s["state"] for s in truth(session, ends + again)], ["working", "done"])


if __name__ == "__main__":
    unittest.main()
