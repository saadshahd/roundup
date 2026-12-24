#!/usr/bin/env python3
"""L5398, L89: the repo-wide scans run in the lane every PR runs, and a gated check runs as written."""
from pathlib import Path
import subprocess
import unittest

ROOT = Path(__file__).resolve().parent.parent


def dry_run(recipe):
    return subprocess.run(['just', '--dry-run', recipe], cwd=ROOT, check=True, capture_output=True, text=True).stderr


class LintRepo(unittest.TestCase):
    def test_l5398_repo_wide_scans_run_in_the_lane_every_pr_runs(self):
        self.assertIn('just lint-rust-all', dry_run('lint-rust'))
        self.assertIn('scan.py web', dry_run('lint-rust-all'))
        self.assertNotIn('scan.py web', dry_run('lint-web-all'))

    def test_l89_a_gated_command_keeps_its_quoted_arguments(self):
        for gate in (['if-rust', ''], ['if-changed', '', 'loop']):
            ran = subprocess.run(['just', *gate, 'bash', '-c', 'echo "a  b" && exit 3'], cwd=ROOT, stdin=subprocess.DEVNULL, capture_output=True, text=True)
            self.assertEqual((ran.returncode, ran.stdout), (3, 'a  b\n'), gate)


if __name__ == '__main__':
    unittest.main()
