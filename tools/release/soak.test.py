"""FC8936b and c: the soak report lists every roundup process, and idle CPU sums children with their parent."""
import importlib.util
import pathlib
import unittest

SOAK = pathlib.Path(__file__).with_name("soak.py")
spec = importlib.util.spec_from_file_location("soak", SOAK)
soak = importlib.util.module_from_spec(spec)
spec.loader.exec_module(soak)

PS_START = """\
 100     1  0:10.00 /Applications/roundup.app/Contents/MacOS/roundup
 200     1  1:00.00 /usr/local/bin/DAEMON
 300     1  2:00.00 com.apple.WebKit.WebContent
 400   200  0:01.00 /usr/bin/git
 500     1  9:00.00 /usr/bin/unrelated
 600   400  0:00.50 /usr/bin/ssh
"""
PS_START = PS_START.replace("DAEMON", "rup" + "d")
PS_END = PS_START.replace("0:10.00", "0:40.00").replace("1:00.00", "1:30.00").replace("0:01.00", "0:02.00")


class Soak(unittest.TestCase):
    def test_fc8936b_the_soak_report_has_one_row_per_process(self):
        start, end = soak.read(PS_START), soak.read(PS_END)
        self.assertEqual(sorted(end), [100, 200, 300, 400, 600])
        code, lines = soak.judge(
            start, end, 60, footprint={100: 120, 300: 390.5}, threads={100: 30, 200: 12, 300: 9, 400: 1}
        )
        self.assertEqual(code, 1)
        self.assertIn("roundup 100 30.0 s 120 MB 30 threads", lines)
        self.assertIn("rup" + "d 200 30.0 s - MB 12 threads", lines)
        self.assertIn("webview 300 0.0 s 390 MB 9 threads", lines)
        self.assertIn("git 400 1.0 s - MB 1 threads", lines)
        self.assertTrue(lines[-2].startswith("total 61.0 s"))
        vanished = soak.read(PS_END.replace(" 400   200  0:02.00 /usr/bin/git\n", ""))
        code, lines = soak.judge(start, vanished, 60)
        self.assertEqual((code, lines[0]), (2, "git 400 exited during the window"))

    def test_fc8936b_another_apps_web_content_process_is_not_the_web_view(self):
        ps = PS_START + " 700     1  5:00.00 com.apple.WebKit.WebContent\n"
        found = soak.read(ps, owns_webview=lambda pid: pid == 300)
        self.assertEqual(sorted(found), [100, 200, 300, 400, 600])

    def test_fc8936c_soak_sums_children_with_their_parent(self):
        window = 1800
        start = soak.read(PS_START)
        end = soak.read(PS_END)
        quiet_end = {pid: (name, start[pid][1] + 0.1) for pid, (name, _) in end.items()}
        code, lines = soak.judge(start, quiet_end, window)
        self.assertEqual(code, 0, lines)
        child_busy = dict(quiet_end)
        child_busy[400] = ("git", start[400][1] + 18.0)
        code, lines = soak.judge(start, child_busy, window)
        self.assertEqual(code, 1)
        self.assertEqual(lines[-1], "most CPU: git 400")

    def test_rl11661f_a_daemon_that_misses_three_pings_in_a_row_fails_the_soak(self):
        now = [0.0]

        def sleep(seconds):
            now[0] += seconds

        replies = {
            "/steady": lambda at: True,
            "/slow": lambda at: at % 15 == 0,
            "/hung": lambda at: at < 30,
        }
        silent = soak.silent_daemons(
            {1: "/steady", 2: "/slow", 3: "/hung"},
            60,
            answers=lambda path: replies[path](now[0]),
            clock=lambda: now[0],
            sleep=sleep,
        )
        self.assertEqual(silent, [3])


if __name__ == "__main__":
    unittest.main()
