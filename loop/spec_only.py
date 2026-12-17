#!/usr/bin/env python3
"""L125: a PR that changes only `scenarios/` must not close a non-specify Issue.

Usage: spec_only.py <base>; the PR body is in $PR_BODY, the changed files are `git diff --name-only <base> HEAD`.
"""
import json
import os
import re
import subprocess
import sys
import urllib.error
import urllib.request

CLOSES = re.compile(
    r'\b(?:close[sd]?|fix(?:e[sd])?|resolve[sd]?):?\s+'
    r'(?:https://github\.com/([\w.-]+/[\w.-]+)/issues/|([\w.-]+/[\w.-]+)#|#)(\d+)',
    re.IGNORECASE)
MODE_SPECIFY = re.compile(r'^Mode:\s*specify\s*$', re.M | re.I)


def closed_refs(body):
    default_repo = os.environ.get('GITHUB_REPOSITORY', '')
    return [(full or short or default_repo, num) for full, short, num in CLOSES.findall(body or '')]


def closed_issues(body):
    return [num for _, num in closed_refs(body)]


def issue_is_specify(repo, number):
    """True when Issue `number` in `repo` explicitly carries `Mode: specify`; False on any other mode or lookup failure."""
    if not repo:
        return False
    req = urllib.request.Request(f'https://api.github.com/repos/{repo}/issues/{number}',
                                 headers={'Accept': 'application/vnd.github+json', 'User-Agent': 'roundup-spec-only'})
    if token := os.environ.get('GH_TOKEN') or os.environ.get('GITHUB_TOKEN'):
        req.add_header('Authorization', f'Bearer {token}')
    try:
        with urllib.request.urlopen(req, timeout=10) as resp:
            body = json.loads(resp.read()).get('body') or ''
    except (OSError, ValueError, urllib.error.URLError):
        return False
    return MODE_SPECIFY.search(body) is not None


def only_scenarios(files):
    return bool(files) and all(f.startswith('scenarios/') for f in files)


def violation(files, body, is_specify=None):
    """The message that fails the PR, or None. Allows closing an Issue when `is_specify(number)` returns True."""
    refs = closed_refs(body)
    if only_scenarios(files) and refs:
        blocked = [n for repo, n in refs if not (is_specify(repo, n) if callable(is_specify) else False)]
        if not blocked:
            return None
        numbers = ', '.join('#' + n for n in dict.fromkeys(blocked))
        return (f'This PR changes only scenarios/ files but its body closes {numbers}. Merging would close an Issue '
                'that is not Mode: specify without building code. Write "Refs #N" instead of Closes, Fixes or Resolves.')
    return None


def main(base):
    files = subprocess.run(['git', 'diff', '--name-only', base, 'HEAD'], check=True, capture_output=True,
                           text=True).stdout.split()
    message = violation(files, os.environ.get('PR_BODY', ''), is_specify=issue_is_specify)
    if message:
        print(f'::error::{message}')
        return 1
    return 0


if __name__ == '__main__':
    sys.exit(main(sys.argv[1]))
