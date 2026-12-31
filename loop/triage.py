#!/usr/bin/env python3
"""L34: Sonnet CI judge for bot-filed Issues (`claude[bot]` / `github-actions[bot]`) and the error reports the roundup App files.
Exit 3 from `task` or `next`: nothing to triage. Exit 4: GitHub could not be read or written."""
import json
import os
import re
import secrets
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
REPORT_MARKER = '<!-- triage:approve report -->'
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


def recent_approvals(now=None, marker=APPROVE_MARKER):
    """Count `marker` comments by `github-actions[bot]` in the last hour. App reports have a marker of their
    own (`REPORT_MARKER`), so they use none of the bot-filed Issues' cap."""
    now = time.time() if now is None else now
    since = datetime.fromtimestamp(now - CAP_WINDOW, timezone.utc).strftime('%Y-%m-%dT%H:%M:%SZ')
    pages = orders.gh('api', f'repos/{{owner}}/{{repo}}/issues/comments?since={since}&per_page=100',
                      '--paginate', '--slurp')
    return sum(
        1 for page in pages for c in page
        if (c.get('user') or {}).get('login') == orders.BOT
        and (c.get('body') or '').startswith(marker)
        and orders.created(c['created_at']) >= now - CAP_WINDOW
    )


def already_triaged(number):
    """Whether `number` already has a `<!-- triage:...` comment from `github-actions[bot]`."""
    return bool(orders.marked(number, PREFIX))


def judged(issue):
    """Whether the unapproved `issue` already has its verdict. An App report that is open after a reject was reopened or never closed,
    and one with an approve comment but no thumbs-up lost its approval halfway, so each is judged again."""
    if not orders.app_report(issue):
        return already_triaged(issue['number'])
    return any(c['body'].startswith(USER_MARKER) for c in orders.marked(issue['number'], PREFIX)[-1:])


def reopened_by_user(number):
    """Whether the user was the last to reopen Issue `number`: their word that it builds."""
    pages = orders.gh('api', f'repos/{{owner}}/{{repo}}/issues/{number}/events?per_page=100', '--paginate', '--slurp')
    actors = [(event.get('actor') or {}).get('login') for page in pages for event in page if event['event'] == 'reopened']
    return actors[-1:] == [orders.OWNER]


def next_issue(after=0, now=None):
    """Return the oldest open Issue that needs approval and is not yet approved, held by `WAITS`, or triaged; else None. App reports
    numbered up to `after` are passed over, so a report the judge failed on waits for the next sweep and the others go on; so
    are all of them once their hourly cap is reached."""
    issues = orders.rest_issues('state=open')
    candidates = sorted(
        (i for i in issues if i.get('state') == 'open' and orders.needs_approval(i) and not orders.waits(i)
         and (i['number'] > after or not orders.app_report(i))),
        key=lambda i: i['number'],
    )
    if any(map(orders.app_report, candidates)) and recent_approvals(now, REPORT_MARKER) >= APPROVE_CAP:
        candidates = [i for i in candidates if not orders.app_report(i)]
    if not candidates:
        return None
    approved = orders.approvals(candidates)
    for issue in candidates:
        if issue['number'] not in approved and not judged(issue):
            return issue['number']
    return None


def open_issue_titles(exclude):
    """Compact list of open Issues (number + title) for duplicate detection, without a stranger's (L128)."""
    items = orders.gh('issue', 'list', '--state', 'open', '--limit', '200', '--json', 'number,title,labels,author')
    lines = []
    for item in items:
        if item['number'] == exclude or not orders.trusted(orders.login(item.get('author'))):
            continue
        labels = ', '.join(label['name'] for label in item.get('labels') or [])
        suffix = f' [{labels}]' if labels else ''
        lines.append(f"- #{item['number']}: {item['title']}{suffix}")
    return '\n'.join(lines) or '- none'


def triage_task(number, now=None):
    """Prepare the triage task for bot-filed Issue or App report `number`.
    Returns `(mode, payload)` where `mode` is:
    - `'skip'` when the Issue is not eligible (closed, PR, written by a person, already triaged, or already approved), or is
      an App report past the hourly cap, which the next sweep takes;
    - `'fast'` with a verdict dict when no model is needed: L118 frozen or the hourly cap forces `user`, or the user reopened an App
      report, which approves it;
    - `'run'` with the task markdown string for the Sonnet judge."""
    issue = orders.gh('api', f'repos/{{owner}}/{{repo}}/issues/{number}')
    if issue.get('state') != 'open' or 'pull_request' in issue or not orders.needs_approval(issue):
        return 'skip', None
    if judged(issue) or number in orders.approvals([issue]):
        return 'skip', None
    if orders.frozen(issue):
        return 'fast', {
            'verdict': 'user',
            'reason': 'Issue touches L118 frozen loop machinery; only the owner approves loop changes.',
        }
    report = orders.app_report(issue)
    if report and reopened_by_user(number):
        return 'fast', {'verdict': 'approve', 'reason': 'The user reopened this report, so it builds.'}
    if report and recent_approvals(now, REPORT_MARKER) >= APPROVE_CAP:
        print(f'App report #{number} waits for the next sweep: {APPROVE_CAP} reports were approved in the last hour', file=sys.stderr)
        return 'skip', None
    if not report and recent_approvals(now) >= APPROVE_CAP:
        return 'fast', {
            'verdict': 'user',
            'reason': f'Hourly auto-approval cap ({APPROVE_CAP}/hr) reached; escalating to owner.',
        }
    labels = ', '.join(label['name'] for label in issue.get('labels') or []) or 'none'
    fence = f'issue-text-{secrets.token_hex(4)}'
    body = issue.get('body') or '(empty)'
    task = '\n'.join([
        f"Triage {'App report' if report else 'bot-filed Issue'} #{number}: {issue['html_url']}",
        f"Filer: {'the roundup App, through the account of the user' if report else orders.filer(issue)}",
        f"Title: {issue['title']}",
        f"Labels: {labels}",
        '',
        'Issue body:',
        *([f'<{fence}>', body, f'</{fence}>'] if report else [body]),
        '',
        'Open Issues (for duplicate detection):',
        open_issue_titles(number),
    ])
    return 'run', task


def parse_verdict(answer, ran):
    """Parse model JSON answer; fail closed to `user`, marked `failed`, on any missing/invalid verdict or reason."""
    fallback = {'verdict': 'user', 'failed': True, 'reason': (
        'Triage judge returned no valid verdict; escalating to owner.'
        if ran else 'Triage judge did no model work; escalating to owner.'
    )}
    try:
        data = json.loads(answer) if answer.strip() else {}
    except ValueError:
        return fallback
    if not isinstance(data, dict):
        return fallback
    verdict = data.get('verdict')
    reason = ' '.join(str(data.get('reason') or '').split()).strip()
    if verdict not in VERDICTS or not reason:
        return fallback
    out = {'verdict': verdict, 'reason': reason[:500]}
    dup = data.get('duplicate_of')
    if isinstance(dup, int) and not isinstance(dup, bool) and dup > 0:
        out['duplicate_of'] = dup
    return out


def read(path):
    """The GitHub object at `path` under the repository, or None when there is none."""
    try:
        return orders.gh('api', f'repos/{{owner}}/{{repo}}/{path}')
    except subprocess.CalledProcessError as error:
        if re.search(r'HTTP (404|410)', error.stderr or ''):
            return None
        raise


def build_holds(report, fixes):
    """Whether the build `report` came from may hold one of the merge commits `fixes`: the error outlived its fix. A commit GitHub cannot
    compare counts as held, since a needless build costs less than a wrong close."""
    build = re.search(r'^## Diagnostics\s+- roundup \S+ \(([0-9a-f]{7,40})\)', report['body'], re.M)
    compared = [read(f'compare/{fix}...{build[1]}?per_page=1') for fix in fixes] if build else []
    return any(found is None or found['status'] in ('ahead', 'identical') for found in compared)


def closing_target(report, target):
    """What Issue or PR number `target` lets triage do with `report`: `'duplicate'` when it is an open work Issue, `'settled'` when it
    is a closed one or a merged PR that changed more than scenarios and the report's build lacks its fix, else None. An Issue
    counts only when its number is lower, so two reports never close each other."""
    found = read(f'issues/{target}')
    if found is None:
        return None
    if 'pull_request' in found:
        pull = read(f'pulls/{target}')
        if not pull['merged_at']:
            return None
        files = orders.gh('api', f'repos/{{owner}}/{{repo}}/pulls/{target}/files?per_page=100', '--paginate', '--slurp')
        built = any(not changed['filename'].startswith('scenarios/') for page in files for changed in page)
        return 'settled' if built and not build_holds(report, [pull['merge_commit_sha']]) else None
    if found['number'] >= report['number'] or not orders.work_issue(found):
        return None
    if found['state'] == 'open':
        return 'duplicate'
    if found['state_reason'] == 'not_planned':
        return 'settled'
    if found['state_reason'] != 'completed':
        return None
    closers = orders.graphql(f'issue(number:{target}){{closedByPullRequestsReferences(first:50,includeClosedPrs:true)'
                             '{nodes{merged mergeCommit{oid}}}}')['issue']['closedByPullRequestsReferences']['nodes']
    return None if build_holds(report, [pr['mergeCommit']['oid'] for pr in closers if pr['merged']]) else 'settled'


ALSO_SEEN = '## Also seen'
EVIDENCE_CAP = 600


def with_evidence(body, report):
    """`body` with one line of what `report` saw under its Also seen heading, which goes above Done when, or last. The report's words are
    untrusted: they become one code span on one line, so none is read as a queue field, a heading or a mention."""
    entry = f'- #{report["number"]}: '
    if entry in body:
        return body
    seen = re.search(r'^## What happened\s*$(.*?)^## Done when', report['body'], re.M | re.S)[1]
    versions = re.search(r'^## Diagnostics\s+- (.*)$', report['body'], re.M)[1]
    words, versions = (' '.join(text.replace('`', "'").split())[:EVIDENCE_CAP] for text in (seen, versions))
    entry += f'`{words}` on `{versions}`'
    if heading := re.search(rf'^{ALSO_SEEN}\s*$', body, re.M):
        return f'{body[:heading.start()]}{ALSO_SEEN}\n\n{entry}\n\n{body[heading.end():].lstrip()}'
    done = re.search(r'^## Done when\s*$', body, re.M)
    if not done:
        return f'{body.rstrip()}\n\n{ALSO_SEEN}\n\n{entry}\n'
    return f'{body[:done.start()]}{ALSO_SEEN}\n\n{entry}\n\n{body[done.start():]}'


def approve(number, marker, reason):
    """Record the approval of Issue `number`, release it with a thumbs-up and start a build pick."""
    builder.comment(number, f'{marker}\n{reason}')
    orders.call('api', f'repos/{{owner}}/{{repo}}/issues/{number}/reactions', '-f', 'content=+1')
    orders.call('workflow', 'run', 'build.yml', '--ref', 'main')


REOPEN = 'If this is wrong, reopen this Issue and it builds.'


def post_report(report, parsed):
    """Apply the judge's verdict to an App report. Only a reject whose target holds up closes it; doubt builds it."""
    number, reason, target = report['number'], parsed['reason'], parsed.get('duplicate_of')
    if parsed['verdict'] != 'reject':
        approve(number, REPORT_MARKER, reason)
        return
    kind = closing_target(report, target) if target else 'refusal'
    if kind is None:
        approve(number, REPORT_MARKER, f'Triage named #{target}, which does not settle this report, so it builds. Its reason: {reason}')
        return
    if kind == 'duplicate':
        path = f'repos/{{owner}}/{{repo}}/issues/{target}'
        body = orders.gh('api', path)['body'] or ''
        if (added := with_evidence(body, report)) != body:
            orders.call('api', '-X', 'PATCH', path, '-f', f'body={added}')
        reason = f'Duplicate of #{target}, which now lists what this report saw. {reason}'
    elif kind == 'settled':
        reason = f'Settled by #{target}. {reason}'
    builder.comment(number, f'{REJECT_MARKER}\n{reason}\n\n{REOPEN}')
    orders.call('api', '-X', 'PATCH', f'repos/{{owner}}/{{repo}}/issues/{number}', '-f', 'state=closed',
                '-f', f'state_reason={"duplicate" if kind == "duplicate" else "not_planned"}')


def triage_post(number, answer, ran):
    """Apply the triage verdict to Issue `number`. An App report with no valid verdict stays untouched for the next sweep; any other
    Issue fails closed to `user` on an invalid or missing verdict, and both do when the Issue touches L118 frozen loop machinery."""
    issue = orders.gh('api', f'repos/{{owner}}/{{repo}}/issues/{number}')
    if issue.get('state') != 'open' or 'pull_request' in issue:
        print(f'Issue #{number} is not open; skipping triage post')
        return
    report = orders.app_report(issue)
    if judged(issue) or report and number in orders.approvals([issue]):
        print(f'Issue #{number} already triaged; skipping triage post')
        return
    parsed = parse_verdict(answer, ran)
    if report and parsed.get('failed'):
        print(f'::warning::App report #{number} got no verdict; the next sweep judges it again')
        return
    if parsed['verdict'] == 'approve' and orders.frozen(issue):
        parsed = {
            'verdict': 'user',
            'reason': 'Issue touches L118 frozen loop machinery; only the owner approves loop changes.',
        }
    elif report:
        post_report(issue, parsed)
        return
    verdict, reason = parsed['verdict'], parsed['reason']
    if verdict == 'approve':
        approve(number, APPROVE_MARKER, reason)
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
        case ['next', *after] if len(after) < 2 and all(number.isdigit() for number in after):
            number = next_issue(*map(int, after))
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
            print('usage: triage.py next [<issue just triaged>] | task <issue> <answer-file> | post <issue> <ran>', file=sys.stderr)
            return 2


if __name__ == '__main__':
    try:
        sys.exit(main(sys.argv[1:]))
    except (OSError, ValueError, KeyError, TypeError, subprocess.SubprocessError) as error:
        print(f'triage: {error}', file=sys.stderr)
        sys.exit(4)
