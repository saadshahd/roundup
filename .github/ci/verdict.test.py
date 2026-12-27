import json
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]

GH = f"""#!{sys.executable}
import json, os, re, shutil, subprocess, sys
from pathlib import Path
stub, args = Path(os.environ['STUB']), sys.argv[1:]
option = lambda name: args[args.index(name) + 1]
if args[:2] == ['run', 'download']:
    held = stub / 'artifacts' / args[2] / option('-n')
    if not held.is_dir():
        sys.exit('no artifact matches')
    shutil.copytree(held, option('-D'), dirs_exist_ok=True)
    sys.exit(0)
path = next(arg for arg in args[1:] if arg.startswith('repos/o/r/')).split('?')[0].removeprefix('repos/o/r/')
answer = stub / (path.replace('/', '_') + '.json')
if not answer.exists():
    sys.exit('HTTP 404 ' + path)
if '--jq' not in args:
    sys.exit(print(answer.read_text()))
sys.exit(subprocess.run(['jq', '-rc', option('--jq'), str(answer)]).returncode)
"""

CARGO = f"""#!{sys.executable}
import re, sys
from pathlib import Path
args = sys.argv[1:]
if args[0] != 'nextest':
    sys.exit(0)
broken = Path('broken').exists()
if broken:
    sys.exit('error: could not compile')
red = Path('red').read_text().split() if Path('red').exists() else []
held = Path('tests').read_text().split()
asked = [name for name in re.findall(r'test\\(=([^)]+)\\)', args[args.index('-E') + 1]) if name in held]
if not asked:
    sys.exit(4)
rows = ''.join(f'<testcase classname="a" name="{{n}}">' + ('<failure type="test failure with exit code 101"/>' if n in red else '') + '</testcase>' for n in asked)
report = Path('target/nextest/default')
report.mkdir(parents=True, exist_ok=True)
(report / 'junit.xml').write_text('<testsuites>' + rows + '</testsuites>')
sys.exit(100 if set(asked) & set(red) else 0)
"""


def junit(**tests):
    rows = ''.join(f'<testcase classname="rupd::e2e" name="{name}">'
                   + (f'<failure type="{kind}"/><rerunFailure type="{kind}"/>' if kind else '') + '</testcase>'
                   for name, kind in tests.items())
    return f'<testsuites>{rows}</testsuites>'


ASSERT = 'test failure with exit code 101'


def web(*tests, state='failed', errors=(), module=()):
    rows = [{'id': f'src/a.test.ts::{name}', 'status': status, 'errors': messages} for name, status, messages in tests]
    return {'modules': [{'id': 'src/a.test.ts', 'state': state, 'errors': list(module), 'tests': rows}], 'errors': list(errors)}


class Box(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.dir = Path(temporary.name).resolve()
        self.bin = self.dir / 'bin'
        self.stub = self.dir / 'stub'
        for folder in (self.bin, self.stub, self.dir / 'lane'):
            folder.mkdir()
        self.command('gh', GH)
        self.env = {**os.environ, 'PATH': f"{self.bin}:{os.environ['PATH']}", 'STUB': str(self.stub), 'RUNNER_TEMP': str(self.dir),
                    'GITHUB_REPOSITORY': 'o/r', 'GITHUB_EVENT_NAME': 'pull_request', 'GITHUB_RUN_ID': '9', 'GITHUB_SHA': 'now',
                    'GITHUB_STEP_SUMMARY': str(self.dir / 'summary'), 'GITHUB_OUTPUT': str(self.dir / 'output')}

    def command(self, name, body):
        (self.bin / name).write_text(body)
        (self.bin / name).chmod(0o755)

    def answer(self, path, value):
        (self.stub / (path.replace('/', '_') + '.json')).write_text(json.dumps(value))

    def artifact(self, run, name, value):
        folder = self.stub / 'artifacts' / str(run) / name
        folder.mkdir(parents=True)
        (folder / 'x.json').write_text(value if isinstance(value, str) else json.dumps(value))

    def main_list(self, *lists):
        rows = []
        for run, branch, red in lists:
            rows.append({'expired': False, 'created_at': f'2026-12-{run:02}T00:00:00Z',
                         'workflow_run': {'id': run, 'head_branch': branch, 'repository_id': 1, 'head_repository_id': 1}})
            self.artifact(run, 'main-red-tests', red)
        self.answer('actions/artifacts', {'artifacts': rows})

    def run_script(self, script, *args, cwd=None, **env):
        return subprocess.run([sys.executable, '-B', str(HERE / script), *map(str, args)], cwd=cwd or self.dir,
                              env={**self.env, **env}, capture_output=True, text=True, timeout=60)

    def read(self, name):
        path = self.dir / name
        return path.read_text() if path.exists() else ''


class KnownRed(Box):
    def verdict(self, lane, code, report=None, over_budget=False, **env):
        lane_dir = self.dir / 'lane'
        for old in [*lane_dir.iterdir(), self.dir / 'summary']:
            old.unlink(missing_ok=True)
        if isinstance(report, dict):
            (lane_dir / 'web.json').write_text(json.dumps(report))
            (lane_dir / 'lane.json').write_text(json.dumps({'over_budget': over_budget}))
        elif report:
            (lane_dir / 'junit.xml').write_text(report)
        result = self.run_script('red_tests.py', 'verdict', lane, lane_dir, code, **env)
        self.assertNotIn('Traceback', result.stderr)
        return result.returncode

    def known(self, rust=(), web=()):
        return {'sha': 's', 'tests': {'rust': list(rust), 'web': list(web), 'mac': []}, 'unlisted': []}

    def test_ci12056a_a_lane_passes_when_main_is_red_on_every_failing_test(self):
        self.main_list((3, 'main', self.known(rust=['rupd::e2e one', 'rupd::e2e two'], web=['src/a.test.ts::w'])))
        self.assertEqual(self.verdict('rust2', 100, junit(one=ASSERT, two=ASSERT, fine=None)), 0)
        self.assertIn('`rupd::e2e one`', self.read('summary'))
        self.assertIn('`rupd::e2e two`', self.read('summary'))
        for lane in ('web4', 'first'):
            self.assertEqual(self.verdict(lane, 1, web(('w', 'failed', ['expected 1 to be 2']), ('v', 'passed', []))), 0)

    def test_ci12056a_one_unlisted_test_fails_the_lane_and_is_the_only_one_named_failed(self):
        self.main_list((3, 'main', self.known(rust=['rupd::e2e one'])))
        self.assertEqual(self.verdict('rust2', 100, junit(one=ASSERT, two=ASSERT)), 100)
        ignored, failed = self.read('summary').split('### Failed')
        self.assertIn('`rupd::e2e one`', ignored)
        self.assertIn('`rupd::e2e two`', failed)
        self.assertNotIn('one', failed)
        self.assertEqual(self.verdict('mac', 100, junit(one=ASSERT)), 100)

    def test_ci12056a_a_failure_that_is_no_test_failure_fails_the_lane(self):
        self.main_list((3, 'main', self.known(rust=['rupd::e2e one'], web=['src/a.test.ts::w'])))
        listed = ('w', 'failed', ['expected 1 to be 2'])
        rows = [('build', 'rust1', 101, None), ('written App data', 'rust1', 125, junit(one=ASSERT)),
                ('timeout', 'rust1', 100, junit(one='test timeout')), ('crash', 'rust1', 100, junit(one='test abort')),
                ('no failed test', 'rust1', 100, junit(one=None)), ('torn report', 'rust1', 100, '<testsuites>'),
                ('no web report', 'web1', 1, None), ('killed', 'web1', 137, web(listed)),
                ('web timeout', 'web1', 1, web(('w', 'failed', ['Test timed out in 15000ms.\nmore']))),
                ('hook', 'web1', 1, web(listed, module=['hook broke'])), ('unhandled', 'web1', 1, web(listed, errors=[{}])),
                ('import', 'web1', 1, web(state='failed'))]
        for name, lane, code, report in rows:
            with self.subTest(name):
                self.assertEqual(self.verdict(lane, code, report), code)
        self.assertEqual(self.verdict('web1', 1, web(listed), over_budget=True), 1)

    def test_ci12056a_a_missing_or_unreadable_list_fails_the_lane(self):
        red = junit(one=ASSERT)
        listed = self.known(rust=['rupd::e2e one'])
        self.assertEqual(self.verdict('rust1', 100, red), 100)
        self.main_list()
        self.assertEqual(self.verdict('rust1', 100, red), 100)
        self.main_list((1, 'main', listed), (2, 'main', '{'))
        self.assertEqual(self.verdict('rust1', 100, red), 100)
        self.assertIn('missing or unreadable', self.read('summary'))

    def test_ci12056a_only_the_newest_list_of_main_counts(self):
        listed = self.known(rust=['rupd::e2e one'])
        self.main_list((1, 'main', listed), (2, 'main', self.known()), (3, 'build/x', listed))
        self.assertEqual(self.verdict('rust1', 100, junit(one=ASSERT)), 100)

    def test_ci12056a_main_stays_red_and_publishes_its_failing_tests(self):
        self.assertEqual(self.verdict('rust1', 100, junit(one=ASSERT), GITHUB_EVENT_NAME='push'), 100)
        [report] = (self.dir / 'red').iterdir()
        self.artifact(9, 'red-rust1-2', report.read_text())
        self.artifact(9, 'red-rust2-1', {'tests': ['rupd::e2e fixed'], 'other': []})
        jobs = [('plan', 'success'), ('rust 1', 'failure'), ('rust 2', 'success'), ('web 3', 'failure'), ('mac', 'skipped')]
        self.answer('actions/runs/9/jobs', {'jobs': [{'name': name, 'conclusion': end, 'run_attempt': 2} for name, end in jobs]})
        self.assertEqual(self.run_script('red_tests.py', 'publish', self.dir / 'list.json').returncode, 0)
        self.assertEqual(json.loads(self.read('list.json')),
                         {'sha': 'now', 'tests': {'rust': ['rupd::e2e one'], 'mac': [], 'web': []}, 'unlisted': ['web']})


class Repository(Box):
    def setUp(self):
        super().setUp()
        self.origin = self.dir / 'origin'
        self.git(self.dir, 'init', '-q', '-b', 'main', str(self.origin))
        self.git(self.origin, 'config', 'uploadpack.allowAnySHA1InWant', 'true')

    def git(self, cwd, *args, check=True):
        return subprocess.run(['git', '-c', 'user.email=a@b', '-c', 'user.name=n', '-c', 'commit.gpgsign=false', *args], cwd=cwd,
                              check=check, capture_output=True, text=True).stdout.strip()

    def commit(self, message, **files):
        for name, text in files.items():
            (self.origin / name).write_text(text)
        self.git(self.origin, 'add', '-A')
        self.git(self.origin, 'commit', '-qm', message, '--allow-empty')
        return self.git(self.origin, 'rev-parse', 'HEAD')

    def clone(self, commit, depth):
        work = self.dir / 'work'
        self.git(self.dir, 'init', '-q', str(work))
        self.git(work, 'remote', 'add', 'origin', f'file://{self.origin}')
        self.git(work, 'fetch', '-q', f'--depth={depth}', 'origin', commit)
        self.git(work, 'checkout', '-q', 'FETCH_HEAD')
        return work


class CleanMerge(Repository):
    def setUp(self):
        super().setUp()
        self.fork = self.commit('fork', a='1\n2\n3\n4\n5\n', b='b\n')
        self.git(self.origin, 'checkout', '-qb', 'pr')
        self.branch = self.commit('work', a='1\n2\n3\n4\nfive\n')
        self.git(self.origin, 'checkout', '-q', 'main')

    def merge(self, conclusion='success', main='one\n2\n3\n4\n5\n', edit=None, on_main='ahead'):
        tip = self.commit('main moves', a=main)
        self.git(self.origin, 'checkout', '-q', 'pr')
        self.git(self.origin, 'merge', '-q', '--no-commit', tip, check=False)
        head = self.commit('merge main', **(edit or {}))
        self.answer(f'compare/{tip}...main', {'status': on_main})
        self.answer(f'compare/{tip}...{self.branch}', {'merge_base_commit': {'sha': self.fork}})
        runs = [{'id': 1, 'conclusion': 'success', 'app': {'slug': 'github-actions'}}] if conclusion != 'missing' else []
        if conclusion not in ('success', 'missing'):
            runs.append({'id': 2, 'conclusion': conclusion, 'app': {'slug': 'github-actions'}})
        self.answer(f'commits/{self.branch}/check-runs', {'check_runs': runs})
        result = self.run_script('kept_green.py', cwd=self.clone(head, 1), HEAD_SHA=head)
        self.assertEqual(result.returncode, 0, result.stderr)
        return self.read('output')

    def test_ci12056b_a_clean_merge_after_green_keeps_the_result(self):
        self.assertEqual(self.merge(), f'green={self.branch}\n')
        self.assertIn(self.branch, self.read('summary'))

    def test_ci12056b_a_merge_with_an_edit_runs_the_lanes(self):
        self.assertEqual(self.merge(edit={'b': 'edited\n'}), '')

    def test_ci12056b_a_resolved_conflict_runs_the_lanes(self):
        self.assertEqual(self.merge(main='1\n2\n3\n4\nFIVE\n', edit={'a': '1\n2\n3\n4\nfive\n'}), '')

    def test_ci12056b_a_merge_of_another_branch_runs_the_lanes(self):
        self.assertEqual(self.merge(on_main='diverged'), '')

    def test_ci12056b_a_plain_commit_runs_the_lanes(self):
        result = self.run_script('kept_green.py', cwd=self.clone(self.branch, 1), HEAD_SHA=self.branch)
        self.assertEqual((result.returncode, self.read('output')), (0, ''))


def refuses(conclusion):
    return lambda self: self.assertEqual(self.merge(conclusion), '')


for ending in ('failure', 'cancelled', 'skipped', 'missing', None):
    setattr(CleanMerge, f'test_ci12056b_a_clean_merge_after_{ending or "running"}_runs_the_lanes', refuses(ending))


class NewlyRed(Repository):
    def setUp(self):
        super().setUp()
        self.command('cargo', CARGO)
        self.command('pnpm', '#!/bin/sh\n')
        for path in ('tools/ghostty-vt/ci-stage.sh', 'tools/sidecar/bundle.sh', 'tools/e14/reporter.mjs.in', 'loop/app-data.py'):
            (self.origin / path).parent.mkdir(parents=True, exist_ok=True)
            (self.origin / path).write_text('#!/bin/sh\n')
            (self.origin / path).chmod(0o755)
        (self.origin / 'loop/app-data.py').write_text('import subprocess, sys\nsys.exit(subprocess.run(sys.argv[1:]).returncode)\n')
        self.since = self.commit('green', tests='old other', red='')

    def merges(self, *states):
        return [self.merged(number, state) for number, state in enumerate(states, 1)]

    def merged(self, number, files):
        sha = self.commit(f'merge {number}', **files)
        self.answer(f'commits/{sha}/pulls', [{'number': number}])
        return sha

    def blame(self, tests, head, depth=20):
        work = self.clone(head, 1)
        result = self.run_script('blame.py', cwd=work, SUITE='rust', SINCE=self.since, DEPTH=str(depth), GITHUB_SHA=head,
                                 TESTS=json.dumps(tests))
        self.assertEqual(result.returncode, 0, result.stderr)
        return self.read('summary')

    def test_ci12056c_the_newly_red_tests_are_those_off_the_previous_list(self):
        red = lambda *tests, sha='before', unlisted=(): {'sha': sha, 'tests': {'rust': list(tests), 'web': [], 'mac': []}, 'unlisted': list(unlisted)}
        self.main_list((9, 'main', red('a new', 'a old')), (8, 'main', red(sha='died', unlisted=['rust'])), (7, 'main', red('a old')), (6, 'main', red()))
        self.answer('compare/before...now', {'status': 'ahead', 'ahead_by': 4})
        (self.dir / 'list.json').write_text(json.dumps(red('a new', 'a old')))
        result = self.run_script('red_tests.py', 'newly-red', self.dir / 'list.json')
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(json.loads(self.read('output').removeprefix('matrix=')),
                         [{'suite': 'rust', 'runner': 'ubuntu-24.04', 'since': 'before', 'depth': 6, 'tests': ['a new']}])

    def test_ci12056c_each_test_names_the_pr_that_broke_it(self):
        shas = self.merges({'x': '1'}, {'red': 'old'}, {'x': '2'}, {'red': 'old added', 'tests': 'old other added'}, {'x': '3'})
        summary = self.blame(['a old', 'a added'], shas[-1])
        self.assertIn(f'`a old`: broken by #2 ({shas[1][:9]})', summary)
        self.assertIn(f'`a added`: broken by #4 ({shas[3][:9]})', summary)

    def test_ci12056c_a_test_that_passes_on_re_run_is_flaky_and_names_no_pr(self):
        shas = self.merges({'x': '1'}, {'x': '2'})
        summary = self.blame(['a other'], shas[-1])
        self.assertIn('`a other`: flaky', summary)
        self.assertNotIn('#', summary.replace('###', ''))

    def test_ci12056c_a_test_that_fails_before_every_merge_too_names_no_pr(self):
        self.since = self.commit('passed on main, not here', red='old')
        shas = self.merges({'x': '1'}, {'x': '2'})
        self.assertIn('`a old`: no PR named', self.blame(['a old'], shas[-1]))

    def test_ci12056c_a_merge_that_does_not_build_names_no_pr(self):
        shas = self.merges({'broken': ''}, {'red': 'old'})
        self.git(self.origin, 'rm', '-q', 'broken')
        head = self.merged(3, {'x': '3'})
        self.assertIn('`a old`: no PR named: it could not be re-run at ' , self.blame(['a old'], head))
        self.assertEqual(len(shas), 2)


class Lanes(unittest.TestCase):
    """CI8179d: `check` passes on planned skips alone."""

    def problems(self, event='pull_request', outputs=None, **results):
        needs = {'plan': {'result': 'success', 'outputs': outputs or {}}}
        for lane, result in results.items():
            needs.setdefault(lane.replace('_', '-'), {})['result'] = result
        run = subprocess.run([sys.executable, '-B', str(HERE / 'lanes.py')], capture_output=True, text=True,
                             env={**os.environ, 'NEEDS': json.dumps(needs), 'EVENT': event})
        self.assertEqual(run.returncode, int(bool(run.stdout)), run.stderr)
        return run.stdout.replace('::error::', '').splitlines()

    def test_ci8179d_a_plan_that_did_not_succeed_fails_whatever_the_lanes_say(self):
        for result in ('failure', 'cancelled', 'skipped'):
            self.assertEqual(self.problems(plan=result, rust='skipped', web='skipped'), [f'plan ended {result}'])

    def test_ci8179d_a_skip_passes_only_where_the_plan_selected_nothing(self):
        lanes = {'rust': 'rust_lanes', 'contracts': 'rust', 'observers': 'release', 'apple': 'rust', 'mac': 'mac', 'web': 'web',
                 'chromium': 'chromium', 'first': 'first', 'install-line': 'install'}
        self.assertEqual(self.problems(**dict.fromkeys(lanes, 'skipped')), [])
        for lane, output in lanes.items():
            self.assertEqual(self.problems(outputs={output: 'x'}, **{lane: 'skipped'}),
                             [f'{lane} ended skipped, though plan selected it'])
            for result in ('failure', 'cancelled'):
                self.assertEqual(self.problems(**{lane: result}), [f'{lane} ended {result}'])

    def test_c9b_the_size_gate_may_skip_a_pull_request_that_cannot_move_rupd_and_no_rust_push(self):
        self.assertEqual(self.problems(outputs={'rust': 'true'}, observers='skipped'), [])
        self.assertEqual(len(self.problems('push', {'rust': 'true'}, observers='skipped')), 1)
        self.assertEqual(len(self.problems('push', {'release': 'true'}, observers='skipped')), 1)
        self.assertEqual(self.problems('push', observers='skipped'), [])

    def test_ci8179d_daemon_may_skip_without_web_or_with_its_build_cached(self):
        self.assertEqual(self.problems(outputs={'rust': 'true'}, daemon='skipped'), [])
        self.assertEqual(self.problems(outputs={'web': 'true', 'daemon_hit': 'true'}, daemon='skipped'), [])
        self.assertEqual(len(self.problems(outputs={'web': 'true'}, daemon='skipped')), 1)

    def test_ci8179d_an_unknown_lane_and_the_main_lint_of_a_push_may_not_skip(self):
        self.assertEqual(len(self.problems(novel='skipped')), 1)
        self.assertEqual(self.problems(outputs={'rust': 'true'}, mac_clippy='skipped'), [])
        self.assertEqual(len(self.problems('push', {'rust': 'true'}, mac_clippy='skipped')), 1)
        self.assertEqual(self.problems(lanes='skipped'), [])
        self.assertEqual(len(self.problems('workflow_dispatch', web='skipped')), 1)
        self.assertEqual(len(self.problems('push', lanes='skipped')), 1)
        self.assertEqual(self.problems('push', cache='skipped', bundle_build='skipped', cache_sweep='skipped'), [])


if __name__ == '__main__':
    unittest.main()
