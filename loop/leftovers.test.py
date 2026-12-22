#!/usr/bin/env python3
import os
import subprocess
import sys
import tempfile
import time
import unittest
import uuid
from pathlib import Path

GUARD = Path(__file__).resolve().parent / 'leftovers.py'
SLEEP = [sys.executable, '-c', 'import time; time.sleep(60)']


def guard(run_id, **env):
    return subprocess.run(
        [sys.executable, str(GUARD), run_id], capture_output=True, text=True, env={**os.environ, **env}
    )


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
        child = subprocess.Popen(SLEEP, env=env)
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

    def test_tp11049d_a_core_known_only_by_its_scratch_home_fails_the_guard(self):
        run_id, other = str(uuid.uuid4()), str(uuid.uuid4())
        children = [
            subprocess.Popen(SLEEP, env={'HOME': f'/tmp/rh{run[:8]}x1y2z3'}) for run in (run_id, other)
        ]
        try:
            time.sleep(0.2)
            result = guard(run_id)
            self.assertEqual(result.returncode, 1)
            self.assertIn(f'leftover pid {children[0].pid}:', result.stderr)
            children[0].wait(timeout=5)
            self.assertIsNone(children[1].poll())
        finally:
            for child in children:
                child.kill()
                child.wait()

    @unittest.skipUnless(sys.platform == 'darwin', 'launchd starts core servers only on macOS')
    def test_tp11049d_a_core_server_that_shows_no_home_fails_the_guard(self):
        run_id = str(uuid.uuid4())
        servers = [subprocess.Popen(SLEEP, env={}) for _ in range(2)]
        with tempfile.TemporaryDirectory() as folder:
            lsof = Path(folder, 'lsof')
            files = [
                f'p{server.pid}\nf3\nn/private/tmp/rh{run[:8]}x1y2z3/.local/state/herdr-core/t1/core.lock\n'
                for server, run in zip(servers, (run_id, str(uuid.uuid4())))
            ]
            lsof.write_text(f"#!/bin/sh\ncat <<'LISTING'\n{''.join(files)}LISTING\n")
            lsof.chmod(0o755)
            try:
                result = guard(run_id, PATH=f'{folder}:{os.environ["PATH"]}')
                self.assertEqual(result.returncode, 1)
                self.assertIn(f'leftover pid {servers[0].pid}:', result.stderr)
                servers[0].wait(timeout=5)
                self.assertIsNone(servers[1].poll())
            finally:
                for server in servers:
                    server.kill()
                    server.wait()

    def test_tp11049d_a_clean_run_passes_the_guard(self):
        started = time.monotonic()
        result = guard(f'made-up-{uuid.uuid4()}')
        self.assertEqual((result.returncode, result.stderr), (0, ''))
        self.assertLess(time.monotonic() - started, 2)


if __name__ == '__main__':
    unittest.main()
