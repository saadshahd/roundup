#!/usr/bin/env python3
"""TP11049d: after a nextest run, kill every process still carrying a NEXTEST_RUN_ID, or the
scratch HOME `rupd_harness.rs` names after its run, and fail naming each.

Usage: leftovers.py [run-id]. With a run id only that run's processes count; with none, any run's.
"""
import os
import re
import signal
import subprocess
import sys

RUN = re.compile(r'(?:^|\s)NEXTEST_RUN_ID=(\S+)')
HOME = re.compile(r'(?:^|\s)HOME=/tmp/rh(\S+)')
TEST = re.compile(r'(?:^|\s)NEXTEST_TEST_NAME=(\S+)')
CORE_FILE = re.compile(r'(?:/private)?(/tmp/rh[^/]+)/\.local/state/herdr-core/')
ASSIGNMENT = re.compile(r'^[A-Za-z_][A-Za-z0-9_]*=')


def table():
    out = subprocess.run(['ps', 'axeww', '-o', 'pid=,command='], capture_output=True, text=True)
    if not out.stdout:
        sys.exit(f'ps failed ({out.returncode}): {out.stderr.strip()}')
    homes = core_homes() if sys.platform == 'darwin' else {}
    return [f'{line} {homes.get(line.split()[0], "")}' for line in out.stdout.splitlines()]


def core_homes():
    """macOS starts a core server through launchd without its HOME, so read the files it holds."""
    out = subprocess.run(
        ['lsof', '-w', '-nP', '-c', 'herdr-core', '-a', '-d', '0-9', '-Fpn'], capture_output=True, text=True
    )
    if out.returncode and out.stderr:
        sys.exit(f'lsof failed ({out.returncode}): {out.stderr.strip()}')
    homes, pid = {}, ''
    for line in out.stdout.splitlines():
        if line.startswith('p'):
            pid = line[1:]
        elif match := CORE_FILE.match(line[1:]):
            homes[pid] = f'HOME={match.group(1)}'
    return homes


def of_run(rest, run_id):
    run, home = RUN.search(rest), HOME.search(rest)
    if not run_id:
        return bool(run or home)
    return bool(run and run.group(1) == run_id) or bool(home and home.group(1).startswith(run_id[:8]))


def leftovers(lines, run_id=None, own=None):
    own = {os.getpid(), os.getppid()} if own is None else own
    found = []
    for line in lines:
        pid, _, rest = line.strip().partition(' ')
        if not pid.isdigit() or int(pid) in own or not of_run(rest, run_id):
            continue
        words = []
        for word in rest.split():
            if ASSIGNMENT.match(word) and words:
                break
            words.append(word)
        test = TEST.search(rest)
        found.append((int(pid), ' '.join(words), test.group(1) if test else '?'))
    return found


def main(argv):
    found = leftovers(table(), argv[1] if len(argv) > 1 else None)
    for pid, command, test in found:
        try:
            os.kill(pid, signal.SIGKILL)
        except ProcessLookupError:
            pass
        print(f'leftover pid {pid}: {command} (test {test})', file=sys.stderr)
    return 1 if found else 0


if __name__ == '__main__':
    sys.exit(main(sys.argv))
