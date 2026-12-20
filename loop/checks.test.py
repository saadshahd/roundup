#!/usr/bin/env python3
import importlib.util
import os
import re
import unittest
from pathlib import Path
from unittest.mock import patch

ROOT = Path(__file__).resolve().parent.parent
spec = importlib.util.spec_from_file_location('builder_test', ROOT / 'loop/builder.test.py')
builder_test = importlib.util.module_from_spec(spec)
spec.loader.exec_module(builder_test)
builder = builder_test.builder

LINKED, MAIN, HEAD, note, pr, ran = (getattr(builder_test, name) for name in ('LINKED', 'MAIN', 'HEAD', 'note', 'pr', 'ran'))


class Actions(builder_test.GitHub):
    """The jobs of each Actions run, by id, and `main`'s completed push runs, by workflow."""

    def __init__(self, jobs, main_runs, **kwargs):
        super().__init__(**kwargs)
        self.jobs, self.main_runs = jobs, main_runs

    def read(self, *args):
        url = args[1] if len(args) > 1 else ''
        if 'branch=main' in url:
            return dict(workflow_runs=self.main_runs[url.split('/workflows/')[1].split('.yml')[0]])
        if found := re.search(r'/actions/runs/(\d+)/jobs', url):
            return dict(jobs=self.jobs[int(found[1])])
        return super().read(*args)


def red(name, *steps):
    return dict(name=name, conclusion='failure', steps=[dict(name=step, conclusion='failure') for step in steps])


class Parks(unittest.TestCase):
    def test_l82_a_check_failure_main_also_has_parks_the_pr_and_starts_no_fix_run(self):
        gates = [red('check'), red('lanes')]
        mine = dict(ran('check', 'FAILURE', 60), detailsUrl='https://github.com/o/r/actions/runs/11/job/5')
        lint = dict(ran('pre', 'FAILURE', 60, 'pre'), detailsUrl='https://github.com/o/r/actions/runs/12/job/6')
        ended = [dict(id=20, conclusion='cancelled'), dict(id=21, conclusion='failure')]
        jobs = {11: gates + [red('rust 2', 'test-rust')], 21: gates + [red('rust 2', 'test-rust'), red('web 4', 'test-web')],
                12: [red('lint', 'clippy')], 22: [red('lint', 'clippy'), red('pre')]}
        view = pr(statusCheckRollup=[mine], **LINKED)
        for rollup, runs in (([mine], dict(check=ended)), ([mine, ran('pre', 'SUCCESS', 90, 'pre')], dict(check=ended)),
                             ([lint], dict(pre=[dict(id=22, conclusion='failure')]))):
            with Actions(jobs, runs, view=dict(view, statusCheckRollup=rollup)) as github, \
                    patch.object(builder_test.engines, 'app_token', return_value='fresh'), patch.dict(os.environ):
                self.assertIsNone(builder.fix_task(9, HEAD, 'check'))
                self.assertEqual([b.split('\n')[0] for b in github.bodies()], ['<!-- fix-parked -->'])
                self.assertRegex(github.bodies_set()[0], rf'<details><summary>For Agents</summary>\n\nParked: `main` fails `(rust 2|lint)` too\.\nMain: {MAIN}\n\n</details>\n$')
                self.assertEqual(github.writes[-2:], [('pr', 'ready', '9', '--undo'), ('api', '-X', 'DELETE', '/installation/token')])
        parks = [note(f'<!-- fix-parked -->\nHead: {HEAD}\nMain: {n}', ago=200) for n in 'xyz']
        rules = ran('rules', 'FAILURE', 60, 'loop')
        for case, (jobs_of, runs, rollup, notes) in {
            'main fails another job': ({**jobs, 21: gates + [red('rust 3', 'test-rust')]}, ended, [mine], []),
            'main passed': ({**jobs, 21: gates}, ended, [mine], []),
            'main fails the job at another step': ({**jobs, 21: gates + [red('rust 2', 'build')]}, ended, [mine], []),
            'the PR also fails a job main passes': ({**jobs, 11: jobs[11] + [red('web 9', 'test-web')]}, ended, [mine], []),
            'only summary jobs failed': ({**jobs, 11: gates}, ended, [mine], []),
            'main has no ended run': (jobs, ended[:1], [mine], []),
            'another failed workflow names no job': ({**jobs, 13: [red('pre')]}, ended, [mine, dict(lint, detailsUrl='https://github.com/o/r/actions/runs/13/job/7')], []),
            'the failed run is unreadable': (jobs, ended, [ran('check', 'FAILURE', 60)], []),
            'rules fails too': (jobs, ended, [mine, rules], []),
            'the PR parked three times': (jobs, ended, [mine], parks),
        }.items():
            with self.subTest(case), Actions(jobs_of, dict(check=runs, pre=[dict(id=22, conclusion='failure')]), view=dict(view, statusCheckRollup=rollup), notes=notes) as github:
                self.assertIn('`check` failed on this head', builder.fix_task(9, HEAD, 'check'))
                self.assertNotIn(('pr', 'ready', '9', '--undo'), github.writes)


if __name__ == '__main__':
    unittest.main()
