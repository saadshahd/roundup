#!/usr/bin/env python3
"""L66: file deduplicated bug Issues from qa.yml sweep artifacts and dispatch triage.yml.
Exit 2: bad usage. Exit 4: GitHub API/CLI error."""
import hashlib
import json
import re
import subprocess
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
import orders  # noqa: E402

MARKER_RE = re.compile(r'<!--\s*qa-finding:([0-9a-f]+)\s*-->')
MAX_ISSUES_PER_RUN = 3
TITLE_LIMIT = 100


def normalize_finding(text):
    """Normalize ephemeral IDs, timestamps, ports, and temp paths for stable fingerprinting."""
    value = str(text or '')
    value = re.sub(r'\bl52-\d{8}T\d{6}-\d+-\d+\b', 'l52-<id>', value)
    value = re.sub(r'\bsweep-\d{8}T\d{6}Z?-\d+\b', 'sweep-<id>', value)
    value = re.sub(r'\b\d{4}-\d{2}-\d{2}[T ]\d{2}:\d{2}:\d{2}(?:\.\d+)?Z?\b', '<ts>', value)
    value = re.sub(r'\b(localhost|127\.0\.0\.1):\d+\b', r'\1:<port>', value)
    value = re.sub(r'\bport\s+\d+\b', 'port <port>', value, flags=re.I)
    value = re.sub(r'(?:/tmp|/var/folders|/home/runner|/Users)/[^\s,;)]+', '<path>', value)
    return ' '.join(value.split()).lower()


def fingerprint(text):
    """Short stable SHA-256 hex digest of a normalized finding."""
    return hashlib.sha256(normalize_finding(text).encode('utf-8')).hexdigest()[:16]


def load_findings(artifact_dir):
    """Read sweep-*.json files in `artifact_dir` and return `(head, findings)`.
    Synthesizes one finding if no sweep record exists, `complete` is false with no
    findings, or no findings were recorded despite a failed sweep."""
    folder = Path(artifact_dir)
    records = sorted(folder.glob('sweep-*.json')) if folder.is_dir() else []
    if not records:
        return 'unknown', [
            {
                'text': 'QA sweep failed with no sweep record (sweep-*.json missing)',
                'scenario': None,
                'test': None,
            }
        ]

    head = 'unknown'
    findings = []
    incomplete_without_findings = False
    for path in records:
        data = json.loads(path.read_text())
        if data.get('head') and head == 'unknown':
            head = str(data['head'])
        items = data.get('findings') or []
        for item in items:
            text = str((item or {}).get('text') or '').strip()
            if text:
                findings.append(
                    {
                        'text': text,
                        'scenario': item.get('scenario'),
                        'test': item.get('test'),
                    }
                )
        if not data.get('complete') and not items:
            incomplete_without_findings = True

    if not findings:
        reason = (
            'QA sweep did not complete (complete=false) and recorded no findings'
            if incomplete_without_findings
            else 'QA sweep failed with no findings recorded'
        )
        findings.append({'text': reason, 'scenario': None, 'test': None})
    return head, findings


def open_finding_index(issues):
    """Return `(fingerprints, titles)` already tracked by open Issues."""
    fingerprints = set()
    titles = set()
    for issue in issues:
        if issue.get('state') != 'open':
            continue
        title = (issue.get('title') or '').strip()
        if title:
            titles.add(title)
        body = issue.get('body') or ''
        fingerprints.update(MARKER_RE.findall(body))
    return fingerprints, titles


def issue_title(text):
    """Compact `qa: ...` Issue title from a finding's text."""
    summary = ' '.join(str(text).split())
    prefix = 'qa: '
    if len(prefix) + len(summary) <= TITLE_LIMIT:
        return prefix + summary
    return prefix + summary[: TITLE_LIMIT - len(prefix) - 1].rstrip() + '…'


def issue_body(finding, digest, head, run_url):
    """Format the GitHub Issue body with deduplication marker, context, and repro."""
    lines = [
        f'<!-- qa-finding:{digest} -->',
        f'QA sweep failed on `main` (`{head}`).',
        '',
        f'- **Sweep run:** {run_url}',
        f'- **Finding:** {finding["text"]}',
    ]
    if finding.get('scenario'):
        lines.append(f'- **Scenario:** {finding["scenario"]}')
    if finding.get('test'):
        lines.append(f'- **Test:** {finding["test"]}')
    lines.extend(
        [
            '',
            'Reproduce locally from `origin/main`:',
            '```sh',
            'loop/qa-sweep.sh',
            '```',
        ]
    )
    return '\n'.join(lines)


def create_issue_and_triage(title, body):
    """Create a `bug` Issue via `gh issue create` and dispatch `triage.yml` on `main`."""
    out = orders.call('issue', 'create', '--label', orders.BUG, '--title', title, '--body', body)
    match = re.search(r'/issues/(\d+)\s*$', out.strip())
    if not match:
        raise ValueError(f'could not parse created Issue number from: {out!r}')
    number = int(match[1])
    orders.call('workflow', 'run', 'triage.yml', '--ref', 'main', '-f', f'issue={number}')
    return number


def report_findings(artifact_dir, run_url, limit=MAX_ISSUES_PER_RUN):
    """Load sweep findings, deduplicate against open Issues, file up to `limit` Issues,
    and dispatch `triage.yml` for each created Issue."""
    head, findings = load_findings(artifact_dir)
    open_issues = orders.rest_issues('state=open')
    known_fps, known_titles = open_finding_index(open_issues)

    created = []
    for finding in findings:
        digest = fingerprint(finding['text'])
        title = issue_title(finding['text'])
        if digest in known_fps or title in known_titles:
            continue
        known_fps.add(digest)
        known_titles.add(title)
        number = create_issue_and_triage(title, issue_body(finding, digest, head, run_url))
        created.append(number)
        if len(created) >= limit:
            break
    return created


def main(args):
    if len(args) != 2 or not args[0] or not args[1]:
        print('usage: qa_issue.py <artifact-dir> <run-url>', file=sys.stderr)
        return 2
    created = report_findings(args[0], args[1])
    for number in created:
        print(f'filed #{number}')
    return 0


if __name__ == '__main__':
    try:
        sys.exit(main(sys.argv[1:]))
    except (OSError, ValueError, KeyError, TypeError, subprocess.SubprocessError) as error:
        print(f'qa_issue: {error}', file=sys.stderr)
        sys.exit(4)
