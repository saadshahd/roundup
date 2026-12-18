#!/usr/bin/env python3
"""L23: push a run's branch to GitHub without losing the run's work to a head that moved meanwhile."""
import os
import json
import subprocess
import sys
import time
from pathlib import Path

# A push that lands while its PR's `check` run is in progress cancels it (check.yml cancels in-progress PR runs), and the
# lanes' minutes are lost. `wait_for_check` holds the push for at most this long, then pushes anyway so the work lands.
WAIT_MINUTES, POLL_SECONDS = 20, 60


def git(*args, env=None):
    return subprocess.run(['git', *args], text=True, capture_output=True, timeout=300, env=env)


def check_running(branch):
    """Whether the newest `check` run of the PR from `branch` is in progress with no job failed yet. A failed job means
    the push that fixes it must go out at once, and a finished run has nothing left to cancel. A `gh` that cannot read the
    runs (a token without `actions: read`) counts as not running: the push is never held on a guess."""
    repo = ['--repo', os.environ['GITHUB_REPOSITORY']] if os.environ.get('GITHUB_REPOSITORY') else []

    def gh(*args):
        done = subprocess.run(['gh', *args, *repo], text=True, capture_output=True, timeout=120)
        if done.returncode:
            raise RuntimeError(done.stderr.strip())
        return json.loads(done.stdout)
    try:
        runs = gh('run', 'list', '--workflow', 'check.yml', '--branch', branch, '--event', 'pull_request', '--limit', '1',
                  '--json', 'databaseId,status')
        if not runs or runs[0]['status'] == 'completed':
            return False
        jobs = gh('run', 'view', str(runs[0]['databaseId']), '--json', 'jobs')['jobs']
    except (RuntimeError, OSError, subprocess.TimeoutExpired, ValueError) as error:
        print(f'push: cannot read the check runs of {branch}, pushing without waiting: {error}', file=sys.stderr)
        return False
    return not any(job['conclusion'] == 'failure' for job in jobs)


def wait_for_check(branch, running=check_running, sleep=time.sleep):
    """Return once the PR from `branch` has no `check` run in progress, or after `WAIT_MINUTES`."""
    for waited in range(WAIT_MINUTES * 60 // POLL_SECONDS):
        if not running(branch):
            return
        if not waited:
            print(f'push: the check run of {branch} is in progress; holding the push until it ends', file=sys.stderr)
        sleep(POLL_SECONDS)
    print(f'push: the check run of {branch} still runs after {WAIT_MINUTES} minutes; pushing', file=sys.stderr)


def worktree(branch):
    """The directory of the worktree on `branch`: a run works in its own, and the checkout a step starts in may not be
    it. `.` when no worktree holds `branch`."""
    listing = git('worktree', 'list', '--porcelain').stdout
    trees = {block.split('\nbranch refs/heads/')[1].split('\n')[0]: block.split('\n')[0].removeprefix('worktree ')
             for block in listing.split('\n\n') if '\nbranch refs/heads/' in block}
    return Path(trees.get(branch, '.'))


def save(branch, account):
    """A run killed at its deadline leaves edits in its worktree that die with the runner. Commit what `branch`'s
    worktree holds uncommitted or untracked, as `account`, bar anything ignored, such as the captures under
    `artifacts/`, so the push that follows keeps it. An exclude pathspec naming an ignored folder makes `git add` fail,
    so `.gitignore` alone bars them. A run killed before it made `branch` left its edits in the checkout the step
    starts in: `branch` is made there first, so they land on it and not on `main`."""
    tree, (name, email) = str(worktree(branch)), account
    if not git('-C', tree, 'status', '--porcelain', '--untracked-files=all').stdout:
        return
    made = () if git('-C', tree, 'rev-parse', '--verify', '--quiet', f'refs/heads/{branch}').stdout else (
        ('switch', '--quiet', '--create', branch),)
    for step in (*made, ('add', '-A'),
                 ('-c', f'user.name={name}', '-c', f'user.email={email}', 'commit', '--no-verify', '-m',
                  'Save the work the run ended with uncommitted', '-m',
                  'The run ended with this work uncommitted; the next run finishes it.', '-m',
                  f"Author-Agent: builder-{os.environ.get('GITHUB_RUN_ID', '0')}")):
        done = git('-C', tree, *step)
        if done.returncode:
            sys.exit(f'saving the uncommitted work of {branch} failed: {done.stderr.strip()}')


def land(remote, branch, account):
    """Push `branch` to `remote`, once its PR's running `check` ends (`wait_for_check`). When the remote head moved during the run (a non-fast-forward rejection), merge it
    into the run's head without a checkout (`git merge-tree`), as `account`, and push that merge once more: the history
    keeps its merges, so a rebase would rewrite it.
    A conflict, or any other failed push, raises SystemExit naming it. Both pushes skip the checkout's hooks: a killed
    run's draft must reach GitHub even when it fails a lint, since the fix run and CI's `pre` judge it there."""
    ref = f'refs/heads/{branch}'
    wait_for_check(branch)

    def said(done):  # the remote URL carries the App token
        return done.stderr.replace(remote, '<remote>').strip()
    first = git('push', '--no-verify', remote, f'{ref}:{ref}')
    if not first.returncode:
        return
    print(f'push: {said(first)}', file=sys.stderr)
    fetched = git('fetch', '--quiet', remote, ref)
    if fetched.returncode:
        sys.exit(f'push of {branch} failed ({said(first)}) and its head cannot be fetched: {said(fetched)}')
    theirs = git('rev-parse', 'FETCH_HEAD').stdout.strip()
    if git('merge-base', '--is-ancestor', theirs, ref).returncode == 0:
        sys.exit(f'push of {branch} failed although the remote head is behind it: {said(first)}')
    tree = git('merge-tree', '--write-tree', ref, theirs)
    if tree.returncode:
        sys.exit(f'{branch} moved on GitHub during the run and its commits conflict with the new head; '
                 f'the run\'s work stays in this checkout, not pushed:\n{tree.stdout.strip()}')
    name, email = account
    env = {**os.environ, 'GIT_AUTHOR_NAME': name, 'GIT_AUTHOR_EMAIL': email,
           'GIT_COMMITTER_NAME': name, 'GIT_COMMITTER_EMAIL': email}
    merged = git('commit-tree', tree.stdout.split()[0], '-p', ref, '-p', theirs, '-m',
                 f'Merge the head of {branch} that moved during the run', '-m',
                 f"Author-Agent: builder-{os.environ.get('GITHUB_RUN_ID', '0')}", env=env)
    if merged.returncode:
        sys.exit(f'merging {branch} failed: {merged.stderr.strip()}')
    second = git('push', '--no-verify', remote, f'{merged.stdout.strip()}:{ref}')
    if second.returncode:
        sys.exit(f'push of {branch} failed after merging its moved head: {said(second)}')
    print(f'{branch} moved during the run; pushed its commits merged onto the new head')
