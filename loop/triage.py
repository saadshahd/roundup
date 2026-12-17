#!/usr/bin/env python3
"""L34: Sonnet CI judge for bot-filed Issues (`claude[bot]` / `github-actions[bot]`).
Exit 3 from `task` or `next`: nothing to triage. Exit 4: GitHub could not be read or written."""
import json
import os
import subprocess
import sys
import time
from datetime import datetime, timezone
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
import builder  # noqa: E402
import orders  # noqa: E402

PREFIX = '<!-- triage:'
APPROVE_MARKER = '<!-- triage:approve -->'
REJECT_MARKER = '<!-- triage:reject -->'
USER_MARKER = '<!-- triage:user -->'
APPROVE_CAP = 10
CAP_WINDOW = 3600
VERDICTS = ('approve', 'reject', 'user')
SCHEMA = {
    'type': 'object',
    'required': ['verdict', 'reason'],
    'properties': {
        'verdict': {'enum': list(VERDICTS)},
        'reason': {'type': 'string'},
        'duplicate_of': {'type': 'integer'},
    },
    'additionalProperties': False,
}


def recent_approvals(now=None):
    """Count `<!-- triage:approve -->` comments by `github-actions[bot]` in the last hour."""
    now = time.time() if now is None else now
    since = datetime.fromtimestamp(now - CAP_WINDOW, timezone.utc).strftime('%Y-%m-%dT%H:%M:%SZ')
    pages = orders.gh('api', f'repos/{{owner}}/{{repo}}/issues/comments?since={since}&per_page=100',
                      '--paginate', '--slurp')
    return sum(
        1 for page in pages for c in page
        if (c.get('user') or {}).get('login') == orders.BOT
        and (c.get('body') or '').startswith(APPROVE_MARKER)
        and orders.created(c['created_at']) >= now - CAP_WINDOW
    )


def already_triaged(number):
    """Whether `number` already has a `<!-- triage:...` comment from `github-actions[bot]`."""
    return bool(orders.marked(number, PREFIX))


def next_issue():
    """Return the oldest open bot-filed Issue not yet approved, held by `WAITS`, or triaged; else None."""
    issues = orders.rest_issues('state=open')
    candidates = sorted(
        (i for i in issues if i.get('state') == 'open' and orders.filer(i) in orders.APPS and not orders.waits(i)),
        key=lambda i: i['number'],
    )
    if not candidates:
        return None
    approved = orders.approvals(candidates)
    for issue in candidates:
        number = issue['number']
        if number not in approved and not already_triaged(number):
            return number
    return None


def open_issue_titles(exclude):
    """Compact list of open Issues (number + title) for duplicate detection."""
    items = orders.gh('issue', 'list', '--state', 'open', '--limit', '200', '--json', 'number,title,labels')
    lines = []
    for item in items:
        if item['number'] == exclude:
            continue
        labels = ', '.join(label['name'] for label in item.get('labels') or [])
        suffix = f' [{labels}]' if labels else ''
        lines.append(f"- #{item['number']}: {item['title']}{suffix}")
    return '\n'.join(lines) or '- none'


def triage_task(number, now=None):
    """Prepare the triage task for bot-filed Issue `number`.
    Returns `(mode, payload)` where `mode` is:
    - `'skip'` when the Issue is not eligible (closed, PR, non-bot filer, already triaged, or already approved);
    - `'fast'` with a verdict dict when L118 frozen or hourly cap forces `user` without calling the model;
    - `'run'` with the task markdown string for the Sonnet judge."""
    issue = orders.gh('api', f'repos/{{owner}}/{{repo}}/issues/{number}')
    if issue.get('state') != 'open' or 'pull_request' in issue or orders.filer(issue) not in orders.APPS:
        return 'skip', None
    if already_triaged(number) or number in orders.approvals([issue]):
        return 'skip', None
    if orders.frozen(issue):
        return 'fast', {
            'verdict': 'user',
            'reason': 'Issue touches L118 frozen loop machinery; only the owner approves loop changes.',
        }
    if recent_approvals(now) >= APPROVE_CAP:
        return 'fast', {
            'verdict': 'user',
            'reason': f'Hourly auto-approval cap ({APPROVE_CAP}/hr) reached; escalating to owner.',
        }
    labels = ', '.join(label['name'] for label in issue.get('labels') or []) or 'none'
    task = '\n'.join([
        f"Triage bot-filed Issue #{number}: {issue['html_url']}",
        f"Filer: {orders.filer(issue)}",
        f"Title: {issue['title']}",
        f"Labels: {labels}",
        '',
        'Issue body:',
        issue.get('body') or '(empty)',
        '',
        'Open Issues (for duplicate detection):',
        open_issue_titles(number),
    ])
    return 'run', task


def parse_verdict(answer, ran):
    """Parse model JSON answer; fail closed to `user` on any missing/invalid verdict or reason."""
    fallback_reason = (
        'Triage judge returned no valid verdict; escalating to owner.'
        if ran else 'Triage judge did no model work; escalating to owner.'
    )
    try:
        data = json.loads(answer) if answer.strip() else {}
    except ValueError:
        return {'verdict': 'user', 'reason': fallback_reason}
    if not isinstance(data, dict):
        return {'verdict': 'user', 'reason': fallback_reason}
    verdict = data.get('verdict')
    reason = ' '.join(str(data.get('reason') or '').split()).strip()
    if verdict not in VERDICTS or not reason:
        return {'verdict': 'user', 'reason': fallback_reason}
    out = {'verdict': verdict, 'reason': reason[:500]}
    dup = data.get('duplicate_of')
    if isinstance(dup, int) and not isinstance(dup, bool) and dup > 0:
        out['duplicate_of'] = dup
    return out


def triage_post(number, answer, ran):
    """Apply the triage verdict to Issue `number`. Fails closed to `user` on invalid/missing verdicts
    or if the Issue touches L118 frozen loop machinery."""
    issue = orders.gh('api', f'repos/{{owner}}/{{repo}}/issues/{number}')
    if issue.get('state') != 'open' or 'pull_request' in issue:
        print(f'Issue #{number} is not open; skipping triage post')
        return
    if already_triaged(number):
        print(f'Issue #{number} already triaged; skipping triage post')
        return
    parsed = parse_verdict(answer, ran)
    if parsed['verdict'] == 'approve' and orders.frozen(issue):
        parsed = {
            'verdict': 'user',
            'reason': 'Issue touches L118 frozen loop machinery; only the owner approves loop changes.',
        }
    verdict, reason = parsed['verdict'], parsed['reason']
    if verdict == 'approve':
        builder.comment(number, f'{APPROVE_MARKER}\n{reason}')
        orders.call('api', f'repos/{{owner}}/{{repo}}/issues/{number}/reactions', '-f', 'content=+1')
        orders.call('workflow', 'run', 'build.yml', '--ref', 'main')
    elif verdict == 'reject':
        dup = parsed.get('duplicate_of')
        if dup and f'#{dup}' not in reason:
            reason = f'{reason} (Duplicate of #{dup}.)'
        orders.call('issue', 'close', str(number), '--reason', 'not planned', '--comment', f'{REJECT_MARKER}\n{reason}')
    else:
        if orders.NEEDS_USER in {label['name'] for label in issue.get('labels') or []}:
            builder.comment(number, f'{USER_MARKER}\n{reason}')
        else:
            orders.call('api', f'repos/{{owner}}/{{repo}}/issues/{number}/labels', '-f', f'labels[]={orders.NEEDS_USER}')
            builder.comment(number, f'{USER_MARKER}\n{reason}')


def main(args):
    match args:
        case ['next']:
            number = next_issue()
            if number is None:
                return 3
            print(number)
            return 0
        case ['task', issue, answer_out] if issue == '' or issue.isdigit():
            number = int(issue) if issue else next_issue()
            if number is None:
                return 3
            mode, payload = triage_task(number)
            if mode == 'skip':
                return 3
            if out := os.environ.get('GITHUB_OUTPUT'):
                with open(out, 'a') as fh:
                    fh.write(f'issue={number}\n')
            if mode == 'fast':
                Path(answer_out).write_text(json.dumps(payload))
                if out := os.environ.get('GITHUB_OUTPUT'):
                    with open(out, 'a') as fh:
                        fh.write('mode=fast\n')
                return 0
            print(payload, end='')
            if out := os.environ.get('GITHUB_OUTPUT'):
                with open(out, 'a') as fh:
                    fh.write('mode=run\n')
            return 0
        case ['post', issue, ran] if issue.isdigit() and ran in ('true', 'false'):
            triage_post(int(issue), sys.stdin.read(), ran == 'true')
            return 0
        case _:
            print('usage: triage.py next | task <issue> <answer-file> | post <issue> <ran>', file=sys.stderr)
            return 2


if __name__ == '__main__':
    try:
        sys.exit(main(sys.argv[1:]))
    except (OSError, ValueError, KeyError, TypeError, subprocess.SubprocessError) as error:
        print(f'triage: {error}', file=sys.stderr)
        sys.exit(4)
