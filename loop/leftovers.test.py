#!/usr/bin/env python3
import os
import subprocess
import sys
import time
import unittest
import uuid
from pathlib import Path

GUARD = Path(__file__).resolve().parent / 'leftovers.py'


def guard(run_id):
    return subprocess.run([sys.executable, str(GUARD), run_id], capture_output=True, text=True)


def alive(pid):
    try:
        os.kill(pid, 0)
    except ProcessLookupError:
        return False
    return True


class Leftovers(unittest.TestCase):
    def test_tp11049d_a_leftover_process_fails_the_guard(self):
        run_id = f'made-up-{uuid.uuid4()}'
        env = dict(os.environ, NEXTEST_RUN_ID=run_id, NEXTEST_TEST_NAME='x::left_over')
        child = subprocess.Popen(['sleep', '60'], env=env)
        try:
            time.sleep(0.2)
            result = guard(run_id)
            self.assertEqual(result.returncode, 1)
            for part in (str(child.pid), 'sleep', 'x::left_over'):
                self.assertIn(part, result.stderr)
            child.wait(timeout=5)
            self.assertFalse(alive(child.pid))
        finally:
            child.kill()
            child.wait()

    def test_tp11049d_a_clean_run_passes_the_guard(self):
        started = time.monotonic()
        result = guard(f'made-up-{uuid.uuid4()}')
        self.assertEqual((result.returncode, result.stderr), (0, ''))
        self.assertLess(time.monotonic() - started, 2)


if __name__ == '__main__':
    unittest.main()
