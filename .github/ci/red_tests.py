import json
import os
import re
import subprocess
import sys
import tempfile
import xml.etree.ElementTree as ET
from pathlib import Path

from workflow import gh, repository, summarize

ARTIFACT = 'main-red-tests'
LIST = 'red-tests.json'
TESTS_FAILED = {'rust': 100, 'mac': 100, 'web': 1}
RUNNERS = {'rust': 'ubuntu-24.04', 'mac': 'macos-latest', 'web': 'ubuntu-24.04'}
ASSERTION = 'test failure with exit code'
TIMED_OUT = re.compile(r'timed out in \d+ ?ms')


def suite_of(lane):
    return 'web' if lane == 'first' else re.sub(r'[ \d]+$', '', lane)


def rust_results(directory):
    statuses, other = {}, []
    for case in ET.parse(directory / 'junit.xml').getroot().iter('testcase'):
        if case.find('skipped') is not None:
            continue
        test = f"{case.attrib['classname']} {case.attrib['name']}"
        final = [found for tag in ('failure', 'error') for found in case.findall(tag)]
        statuses[test] = 'failed' if final else 'passed'
        if final:
            attempts = final + case.findall('rerunFailure') + case.findall('rerunError')
            other += [f'{test}: {kind}' for kind in {attempt.get('type', 'no type') for attempt in attempts}
                      if not kind.startswith(ASSERTION)]
    return statuses, other


def first_line(message):
    return (message.splitlines() or [''])[0]


def web_results(directory):
    report = json.loads((directory / 'web.json').read_text())
    statuses = {}
    other = ['an error outside any test'] if report['errors'] else []
    for module in report['modules']:
        other += [f"{module['id']}: {first_line(error)}" for error in module['errors']]
        failed = [test for test in module['tests'] if test['status'] == 'failed']
        if module['state'] == 'failed' and not failed:
            other.append(f"{module['id']}: failed with no failed test")
        for test in module['tests']:
            if test['status'] != 'skipped':
                statuses[test['id']] = test['status']
        other += [f"{test['id']}: {first_line(error)}" for test in failed for error in test['errors'] if TIMED_OUT.search(error)]
    return statuses, other


RESULTS = {'rust': rust_results, 'mac': rust_results, 'web': web_results}


def lane_failures(lane, directory, code):
    suite = suite_of(lane)
    try:
        statuses, other = RESULTS[suite](directory)
        if re.fullmatch(r'web\d+', lane) and json.loads((directory / 'lane.json').read_text())['over_budget']:
            other.append('the lane is over its time budget')
    except (OSError, ValueError, KeyError, TypeError, ET.ParseError) as error:
        return [], [f'no complete test report: {error!r}']
    if code != TESTS_FAILED[suite]:
        other.append(f'the test command ended with exit {code}')
    failed = sorted(test for test, status in statuses.items() if status == 'failed')
    return failed, other if failed or other else ['the test command failed with no failed test']


def lists():
    found = json.loads(gh('api', f'{repository()}/actions/artifacts?name={ARTIFACT}&per_page=100'))['artifacts']
    of_main = [artifact for artifact in found if not artifact['expired']
               and artifact['workflow_run']['head_branch'] == 'main'
               and artifact['workflow_run']['head_repository_id'] == artifact['workflow_run']['repository_id']]
    return sorted(of_main, key=lambda artifact: artifact['created_at'], reverse=True)


def download(run, name):
    with tempfile.TemporaryDirectory() as directory:
        gh('run', 'download', str(run), '-R', os.environ['GITHUB_REPOSITORY'], '-n', name, '-D', directory)
        return [json.loads(path.read_text()) for path in sorted(Path(directory).glob('*.json'))]


def read_list(artifact):
    [red] = download(artifact['workflow_run']['id'], ARTIFACT)
    return red


def verdict(lane, directory, code):
    failed, other = lane_failures(lane, Path(directory), int(code))
    if os.environ['GITHUB_EVENT_NAME'] != 'pull_request':
        red = Path(os.environ['RUNNER_TEMP']) / 'red'
        red.mkdir(exist_ok=True)
        (red / f'{len(list(red.iterdir()))}.json').write_text(json.dumps({'tests': failed, 'other': other}))
        return int(code)
    known = set()
    if failed:
        try:
            [newest, *_] = lists()
            known = set(read_list(newest)['tests'].get(suite_of(lane), []))
        except (OSError, subprocess.CalledProcessError, ValueError, KeyError, TypeError, AttributeError) as error:
            other.append(f"main's list of red tests is missing or unreadable: {error!r}")
    ignored = [test for test in failed if test in known]
    new = [test for test in failed if test not in known]
    if ignored:
        summarize(f'Ignored ({lane}): red on main too', [f'`{test}`' for test in ignored])
    if not new and not other:
        return 0
    summarize(f'Failed ({lane})', [f'`{test}`' for test in new] + other)
    return int(code)


def publish(path):
    run, repo = os.environ['GITHUB_RUN_ID'], repository()
    lines = gh('api', '--paginate', f'{repo}/actions/runs/{run}/jobs?filter=latest&per_page=100',
               '--jq', '.jobs[] | {name, conclusion, run_attempt}').splitlines()
    tests, unlisted = {suite: set() for suite in RESULTS}, set()
    for job in map(json.loads, lines):
        if job['conclusion'] in ('success', 'skipped', None):
            continue
        if job['name'] == 'plan':
            unlisted |= set(RESULTS)
        suite = suite_of(job['name'])
        if suite not in RESULTS:
            continue
        try:
            reports = download(run, f"red-{job['name'].replace(' ', '')}-{job['run_attempt']}")
        except subprocess.CalledProcessError:
            reports = []
        for report in reports:
            tests[suite] |= set(report['tests'])
        if not reports or any(report['other'] for report in reports):
            unlisted.add(suite)
    red = {'sha': os.environ['GITHUB_SHA'], 'tests': {suite: sorted(found) for suite, found in tests.items()},
           'unlisted': sorted(unlisted)}
    Path(path).write_text(json.dumps(red))
    return 0


def ahead_of(earlier):
    pair = f"{earlier}...{os.environ['GITHUB_SHA']}"
    found = json.loads(gh('api', f'{repository()}/compare/{pair}?per_page=1'))
    return found['ahead_by'] if found['status'] == 'ahead' else None


def newly_red(path):
    red = {suite: tests for suite, tests in json.loads(Path(path).read_text())['tests'].items() if tests}
    rows = []
    for artifact in lists() if red else []:
        if str(artifact['workflow_run']['id']) == os.environ['GITHUB_RUN_ID']:
            continue
        earlier = read_list(artifact)
        usable = [suite for suite in red if suite not in earlier['unlisted']]
        ahead = ahead_of(earlier['sha']) if usable else None
        if ahead is None:
            continue
        for suite in usable:
            new = sorted(set(red.pop(suite)) - set(earlier['tests'][suite]))
            if new:
                rows.append({'suite': suite, 'runner': RUNNERS[suite], 'since': earlier['sha'], 'depth': ahead + 2, 'tests': new})
        if not red:
            break
    with open(os.environ['GITHUB_OUTPUT'], 'a') as output:
        output.write(f"matrix={json.dumps(rows) if rows else ''}\n")
    return 0


if __name__ == '__main__':
    commands = {'verdict': verdict, 'publish': publish, 'newly-red': newly_red}
    sys.exit(commands[sys.argv[1]](*sys.argv[2:]))
