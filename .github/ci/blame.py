import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

from red_tests import rust_results, web_results
from workflow import gh, git, repository, summarize

ABSENT = re.compile(r'no (?:test|bin|library) targets? |did not match any packages')
JUNIT = '[profile.default.junit]\npath = "junit.xml"\n'


class NotRun(Exception):
    pass


def command(*args, **options):
    result = subprocess.run(args, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, **options)
    print(result.stdout, flush=True)
    return result


def required(*args):
    if command(*args).returncode:
        raise NotRun(' '.join(args))


def checkout(commit):
    required('git', 'checkout', '--quiet', '--force', '--detach', commit)
    required('pnpm', 'install', '--frozen-lockfile')


def grouped(tests, separator):
    groups = {}
    for test in tests:
        group, name = test.split(separator, 1)
        groups.setdefault(group, {})[test] = name
    return groups.items()


def rust_target(binary):
    crate, _, target = binary.partition('::')
    if not target:
        return ['-p', crate, '--lib']
    return ['-p', crate, *(['--bin', target[4:]] if target.startswith('bin/') else ['--test', target])]


def rust_statuses(commit, tests, scratch):
    checkout(commit)
    required('tools/ghostty-vt/ci-stage.sh')
    required('cargo', 'build', '-p', 'rupd', '-p', 'rup', '-p', 'terminal', '--features', 'terminal/test-support')
    required('tools/sidecar/bundle.sh', 'target/debug/sidecar', '--local-node')
    config = scratch / 'junit.toml'
    config.write_text(JUNIT)
    report = Path('target/nextest/default')
    found = {}
    for binary, names in grouped(tests, ' '):
        (report / 'junit.xml').unlink(missing_ok=True)
        wanted = ' | '.join(f'test(={name})' for name in names.values())
        result = command('python3', 'loop/app-data.py', 'cargo', 'nextest', 'run', *rust_target(binary), '--ignore-default-filter',
                         '--tool-config-file', f'ci:{config}', '-E', wanted)
        if (report / 'junit.xml').exists():
            found |= rust_results(report)[0]
        elif result.returncode != 4 and not ABSENT.search(result.stdout):
            raise NotRun(f'{binary} did not build')
    return found


def web_statuses(commit, tests, scratch):
    checkout(commit)
    report = scratch / 'web.json'
    found = {}
    for file, names in grouped(tests, '::'):
        if not (Path('apps/desktop') / file).exists():
            continue
        report.unlink(missing_ok=True)
        wanted = '|'.join(re.escape(name).replace(r'\ >\ ', '(?: > | )').replace(r'\ ', ' ') for name in names.values())
        command('python3', 'loop/app-data.py', 'pnpm', '--filter', 'desktop', 'exec', 'vitest', 'run', file, '-t', wanted,
                '--reporter=default', f"--reporter={scratch / 'reporter.mjs'}", env={**os.environ, 'E14_LIFECYCLE': str(report)})
        if not report.exists():
            raise NotRun(f'{file} left no report')
        statuses, other = web_results(scratch)
        if other and not any(test in statuses for test in names):
            raise NotRun(other[0])
        found |= statuses
    return found


STATUSES = {'rust': rust_statuses, 'mac': rust_statuses, 'web': web_statuses}


def pull_request(commit):
    number = gh('api', f'{repository()}/commits/{commit}/pulls', '--jq', '.[0].number // empty').strip()
    return f'#{number} ({commit[:9]})' if number else commit[:9]


def causes(commits, tests, statuses):
    causes, span = {}, {}
    last = len(commits) - 1

    def failing(index, asked):
        try:
            found = statuses(commits[index], asked)
        except NotRun as error:
            for test in asked:
                span.pop(test, None)
                causes[test] = f'no PR named: it could not be re-run at {commits[index][:9]} ({error})'
            return None
        return {test: found.get(test) for test in asked}

    now = failing(last, tests) or {}
    for test, status in now.items():
        if status == 'failed':
            span[test] = (0, last)
        else:
            causes[test] = 'flaky: it passed on re-run' if status == 'passed' else 'no PR named: the re-run found no such test'
    while wide := [test for test, (low, high) in span.items() if high - low > 1]:
        low, high = span[wide[0]]
        middle = (low + high) // 2
        inside = [test for test in wide if span[test][0] < middle < span[test][1]]
        for test, status in (failing(middle, inside) or {}).items():
            low, high = span[test]
            span[test] = (low, middle) if status == 'failed' else (middle, high)
    if untried := [test for test, (low, _) in span.items() if low == 0]:
        for test, status in (failing(0, untried) or {}).items():
            if status == 'failed':
                span.pop(test)
                causes[test] = f'no PR named: here it also fails at {commits[0][:9]}, where main passed it'
    return causes | {test: f'broken by {pull_request(commits[high])}' for test, (_, high) in span.items()}


def main():
    since, head = os.environ['SINCE'], os.environ['GITHUB_SHA']
    git('fetch', '--quiet', '--no-tags', f"--depth={os.environ['DEPTH']}", 'origin', head)
    commits = [since, *git('rev-list', '--first-parent', '--reverse', f'{since}..{head}').split()]
    with tempfile.TemporaryDirectory() as directory:
        scratch = Path(directory)
        shutil.copy('tools/e14/reporter.mjs.in', scratch / 'reporter.mjs')
        try:
            found = causes(commits, json.loads(os.environ['TESTS']),
                           lambda commit, tests: STATUSES[os.environ['SUITE']](commit, tests, scratch))
        finally:
            git('checkout', '--quiet', '--force', '--detach', head)
    summarize('Newly red', [f'`{test}`: {cause}' for test, cause in sorted(found.items())])
    return 0


if __name__ == '__main__':
    sys.exit(main())
