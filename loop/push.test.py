#!/usr/bin/env python3
import importlib.util
import json
import subprocess
import tempfile
import unittest
from contextlib import chdir
from pathlib import Path
from unittest.mock import patch

ROOT = Path(__file__).resolve().parent.parent
spec = importlib.util.spec_from_file_location('push', ROOT / 'loop/push.py')
push = importlib.util.module_from_spec(spec)
spec.loader.exec_module(push)

ACCOUNT = ('claude[bot]', 'claude@test')


def git(cwd, *args):
    return subprocess.run(['git', *args], cwd=cwd, check=True, capture_output=True, text=True).stdout.strip()


class Land(unittest.TestCase):
    def setUp(self):
        patcher = patch.object(push, 'check_running', return_value=False)
        patcher.start()
        self.addCleanup(patcher.stop)

    def moved_head(self, path, file):
        """A bare `github.git` whose `fix` branch another clone advanced by committing `file` after this run's checkout
        started; the run's own clone `work` holds one commit of `run.txt` on top of the old head."""
        bare = f'{path}/github.git'
        git(path, 'init', '--quiet', '--bare', bare)
        for name in ('work', 'other'):
            git(path, 'clone', '--quiet', bare, f'{path}/{name}')
            for key, value in (('user.name', 't'), ('user.email', 't@t'), ('commit.gpgsign', 'false')):
                git(f'{path}/{name}', 'config', key, value)
        work, other = f'{path}/work', f'{path}/other'
        git(work, 'switch', '-q', '-c', 'fix')
        (Path(work) / 'shared.txt').write_text('base\n')
        git(work, 'add', '.')
        git(work, 'commit', '-qm', 'base')
        git(work, 'push', '-q', 'origin', 'fix')
        git(other, 'fetch', '-q', 'origin')
        git(other, 'switch', '-q', '-c', 'fix', 'origin/fix')
        (Path(other) / file).write_text('theirs\n')
        git(other, 'add', '.')
        git(other, 'commit', '-qm', 'moved head')
        git(other, 'push', '-q', 'origin', 'fix')
        (Path(work) / 'run.txt').write_text('mine\n')
        (Path(work) / 'shared.txt').write_text('mine\n')
        git(work, 'add', '.')
        git(work, 'commit', '-qm', 'the run')
        return bare, work

    def test_l23_a_push_rejected_because_the_head_moved_is_merged_and_pushed_again(self):
        with tempfile.TemporaryDirectory() as path:
            bare, work = self.moved_head(path, 'theirs.txt')
            with chdir(work):
                push.land(bare, 'fix', ACCOUNT)
            self.assertEqual(git(bare, 'ls-tree', '--name-only', 'fix').split(), ['run.txt', 'shared.txt', 'theirs.txt'])
            self.assertEqual(git(bare, 'log', '-1', '--format=%an %P', 'fix').count(' '), 2)
            self.assertIn('Author-Agent: builder-', git(bare, 'log', '-1', '--format=%B', 'fix'))

    def test_l23_a_moved_head_that_conflicts_fails_loudly_and_pushes_nothing(self):
        with tempfile.TemporaryDirectory() as path:
            bare, work = self.moved_head(path, 'shared.txt')
            before = git(bare, 'rev-parse', 'fix')
            with chdir(work), self.assertRaises(SystemExit) as stopped:
                push.land(bare, 'fix', ACCOUNT)
            self.assertIn('conflict', str(stopped.exception))
            self.assertEqual(git(bare, 'rev-parse', 'fix'), before)


    def test_l23_a_failing_pre_push_hook_does_not_keep_a_killed_runs_draft_off_github(self):
        with tempfile.TemporaryDirectory() as path:
            bare = f'{path}/github.git'
            git(path, 'init', '--quiet', '--bare', bare)
            git(path, 'clone', '--quiet', bare, f'{path}/work')
            work = f'{path}/work'
            for key, value in (('user.name', 't'), ('user.email', 't@t'), ('commit.gpgsign', 'false')):
                git(work, 'config', key, value)
            hooks = Path(path) / 'hooks'
            hooks.mkdir()
            (hooks / 'pre-push').write_text('#!/bin/sh\necho "lint failed" >&2\nexit 1\n')
            (hooks / 'pre-push').chmod(0o755)
            git(work, 'config', 'core.hooksPath', str(hooks))
            git(work, 'switch', '-q', '-c', 'draft')
            (Path(work) / 'half.ts').write_text('const unfinished =\n')
            git(work, 'add', '.')
            git(work, 'commit', '-qm', 'the killed run')
            with chdir(work):
                push.land(bare, 'draft', ACCOUNT)
            self.assertEqual(git(bare, 'rev-parse', 'draft'), git(work, 'rev-parse', 'HEAD'))

class WaitForCheck(unittest.TestCase):
    def test_l82_a_push_waits_while_the_prs_check_runs_and_goes_out_when_it_ends(self):
        states, slept = iter([True, True, False]), []
        push.wait_for_check('build/x', running=lambda branch: next(states), sleep=slept.append)
        self.assertEqual(slept, [push.POLL_SECONDS] * 2)

    def test_l82_a_check_that_outlasts_the_wait_is_pushed_over_not_waited_on_forever(self):
        slept = []
        push.wait_for_check('build/x', running=lambda branch: True, sleep=slept.append)
        self.assertEqual(len(slept), push.WAIT_MINUTES * 60 // push.POLL_SECONDS)

    def test_l82_a_run_with_a_failed_job_or_no_run_does_not_hold_the_fixing_push(self):
        def gh(runs, jobs):
            def run(args, **_):
                body = runs if args[2] == 'list' else {'jobs': jobs}
                return subprocess.CompletedProcess(args, 0, json.dumps(body), '')
            return run
        for runs, jobs, held in (
                ([{'databaseId': 1, 'status': 'in_progress'}], [{'conclusion': None}, {'conclusion': 'success'}], True),
                ([{'databaseId': 1, 'status': 'in_progress'}], [{'conclusion': 'failure'}], False),
                ([{'databaseId': 1, 'status': 'completed'}], [], False), ([], [], False)):
            with patch.object(push.subprocess, 'run', gh(runs, jobs)):
                self.assertIs(push.check_running('build/x'), held)

    def test_l82_a_gh_that_cannot_read_the_runs_does_not_hold_the_push(self):
        refused = subprocess.CompletedProcess([], 1, '', 'Resource not accessible by integration')
        with patch.object(push.subprocess, 'run', return_value=refused):
            self.assertFalse(push.check_running('build/x'))


class Save(unittest.TestCase):
    def test_l23_work_a_killed_run_left_uncommitted_is_committed_but_not_its_captures_or_ignored_files(self):
        with tempfile.TemporaryDirectory() as path:
            _, work = Land().moved_head(path, 'theirs.txt')
            (Path(work) / '.gitignore').write_text('ignored.log\n/artifacts/\n')  # as the repository's own
            (Path(work) / 'ignored.log').write_text('x\n')
            (Path(work) / 'run.txt').write_text('edited\n')
            (Path(work) / 'artifacts/ux/U1').mkdir(parents=True)
            (Path(work) / 'artifacts/ux/U1/a.png').write_text('capture')
            with chdir(work), patch.dict('os.environ', GITHUB_RUN_ID='77'):
                push.save('fix', ACCOUNT)
                push.save('fix', ACCOUNT)  # nothing left to save
            self.assertEqual(git(work, 'log', '--format=%an|%s', '-2').split('\n'),
                             ['claude[bot]|Save the work the run ended with uncommitted', 't|the run'])
            self.assertEqual(git(work, 'show', '--name-only', '--format=', 'HEAD').split(), ['.gitignore', 'run.txt'])
            self.assertTrue(git(work, 'log', '-1', '--format=%B').endswith('\n\nAuthor-Agent: builder-77'))
            self.assertEqual(git(work, 'status', '--porcelain', '--ignored').split(), ['!!', 'artifacts/', '!!', 'ignored.log'])

    def test_l23_edits_of_a_run_killed_before_it_made_its_branch_land_on_that_branch_not_main(self):
        with tempfile.TemporaryDirectory() as path:
            _, work = Land().moved_head(path, 'theirs.txt')
            main = git(work, 'rev-parse', 'HEAD')
            (Path(work) / 'run.txt').write_text('edited\n')
            with chdir(work):
                push.save('build/issue-1', ACCOUNT)
            self.assertEqual(git(work, 'rev-parse', 'HEAD'), git(work, 'rev-parse', 'build/issue-1'))
            self.assertEqual(git(work, 'rev-list', '--count', f'{main}..build/issue-1'), '1')
            self.assertEqual(git(work, 'rev-parse', 'fix'), main)


if __name__ == '__main__':
    unittest.main()
