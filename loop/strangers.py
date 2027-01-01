#!/usr/bin/env python3
"""L128: one Haiku call sorts each stranger's Issue into `triage` (a label; it waits for the user) or `drop` (closed with a comment).

`asks` reads GitHub and writes the asks; `judge` holds the model's token and reads no GitHub; `apply` writes to GitHub and calls no
model. Exit 3 from `asks`: nothing to sort. Exit 4: GitHub could not be read or written.
At most BATCH calls a run and RUNS runs an hour, however many Issues strangers open."""
import json
import random
import secrets
import subprocess
import sys
import tempfile
import time
from datetime import datetime, timezone
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
import builder  # noqa: E402
import engines  # noqa: E402
import orders  # noqa: E402

LABELS = {'triage': 'stranger:triage', 'drop': 'stranger:drop'}
SCHEMA = {'type': 'object', 'required': ['decision'], 'properties': {'decision': {'enum': list(LABELS)}}, 'additionalProperties': False}
BATCH, RUNS, HOUR = 10, 2, 3600
BODY_CAP = 8000
DROPPED = ('<!-- stranger:drop -->\nThank you for writing. An automated check closed this Issue because it found no question, fault or idea '
           'about roundup in it. If that is wrong, reply here with what it missed, and the owner can reopen it.')


def unsorted(issue):
    """Whether `issue` is an open stranger's Issue that no run has sorted. Its label outlasts an edit and a reopen."""
    return issue.get('state') == 'open' and 'pull_request' not in issue and not orders.work_issue(issue) and \
        not set(LABELS.values()) & {label['name'] for label in issue.get('labels') or []}


def unthumbed(issues):
    """`issues` without those the user put a thumbs-up on: theirs to build, so no run sorts or closes one (L128)."""
    given = orders.thumbs([issue['number'] for issue in issues])
    return [issue for issue in issues if orders.OWNER not in given[issue['number']]]


def runs(now):
    """How many runs of `strangers.yml`, this one among them, began in the last hour."""
    since = datetime.fromtimestamp(now - HOUR, timezone.utc).strftime('%Y-%m-%dT%H:%M:%SZ')
    return orders.gh('api', f'repos/{{owner}}/{{repo}}/actions/workflows/strangers.yml/runs?created=%3E%3D{since}&per_page=1')['total_count']


def ask(issue):
    fence = f'issue-text-{secrets.token_hex(8)}'
    return f"<{fence}>\n{issue['title']}\n\n{(issue.get('body') or '(empty)')[:BODY_CAP]}\n</{fence}>"


def asks(now):
    """{Issue number: its ask} for at most BATCH unsorted Issues, drawn at random so none that keeps failing holds up the rest."""
    waiting = unthumbed([issue for issue in orders.rest_issues('state=open') if unsorted(issue)])
    if waiting and runs(now) > RUNS:
        print(f"{len(waiting)} strangers' Issues wait for the next sweep: {RUNS} runs an hour is the cap", file=sys.stderr)
        return {}
    return {issue['number']: ask(issue) for issue in random.sample(waiting, min(BATCH, len(waiting)))}


def judge(asked):
    """{Issue number: decision} for each of `asked`, one call each. Only the exact answer `drop` drops; a call that fails leaves its
    Issue out, so it waits for the next sweep."""
    decided = {}
    for number, text in asked.items():
        try:
            with tempfile.TemporaryDirectory() as empty:
                answer = engines.haiku('stranger', f'{builder.role("stranger")}\n## Ask\n\n{text}\n', SCHEMA, flags=('--strict-mcp-config',), cwd=empty)
        except (OSError, subprocess.SubprocessError, ValueError, AttributeError) as error:
            print(f'::warning::#{number} got no answer and waits for the next sweep: {type(error).__name__}')
            continue
        decided[number] = 'drop' if answer == {'decision': 'drop'} else 'triage'
    return decided


def apply(decided):
    """Label each decided Issue that is still `unsorted` and `unthumbed`, and close a dropped one. Returns the numbers that failed."""
    failed = []
    for number, decision in decided.items():
        path = f'repos/{{owner}}/{{repo}}/issues/{int(number)}'
        try:
            issue = orders.gh('api', path)
            if not unsorted(issue) or not unthumbed([issue]):
                continue
            orders.call('api', f'{path}/labels', '-f', f'labels[]={LABELS[decision]}')
            if decision == 'drop':
                orders.call('issue', 'close', str(int(number)), '--reason', 'not planned', '--comment', DROPPED)
            print(f'#{number}: {decision}')
        except subprocess.SubprocessError as error:
            print(f'::error::#{number} could not be sorted: {error}')
            failed.append(number)
    return failed


def main(args):
    match args:
        case ['asks', path]:
            found = asks(time.time())
            Path(path).write_text(json.dumps(found))
            return 0 if found else 3
        case ['judge', path, answers]:
            asked = json.loads(Path(path).read_text())
            decided = judge(asked)
            Path(answers).write_text(json.dumps(decided))
            return 0 if decided else 1
        case ['apply', answers]:
            return 4 if apply(json.loads(Path(answers).read_text())) else 0
    print('usage: strangers.py asks <asks file> | judge <asks file> <answers file> | apply <answers file>', file=sys.stderr)
    return 2


if __name__ == '__main__':
    try:
        sys.exit(main(sys.argv[1:]))
    except (OSError, ValueError, KeyError, TypeError, subprocess.SubprocessError) as error:
        print(f'strangers: {error}', file=sys.stderr)
        sys.exit(4)
