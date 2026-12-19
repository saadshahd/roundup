#!/usr/bin/env python3
"""TP11049d: after a nextest run, kill every process still carrying a NEXTEST_RUN_ID and fail naming each.

Usage: leftovers.py [run-id]. With a run id only that run's processes count; with none, any run's.
"""
import os
import re
import signal
import subprocess
import sys

RUN = re.compile(r'(?:^|\s)NEXTEST_RUN_ID=(\S+)')
TEST = re.compile(r'(?:^|\s)NEXTEST_TEST_NAME=(\S+)')
ASSIGNMENT = re.compile(r'^[A-Za-z_][A-Za-z0-9_]*=')


def table():
    out = subprocess.run(['ps', 'eww', 'ax', '-o', 'pid=,command='], capture_output=True, text=True)
    if not out.stdout:
        sys.exit(f'ps failed ({out.returncode}): {out.stderr.strip()}')
    return out.stdout.splitlines()


def leftovers(lines, run_id=None, own=None):
    own = {os.getpid(), os.getppid()} if own is None else own
    found = []
    for line in lines:
        pid, _, rest = line.strip().partition(' ')
        run = RUN.search(rest)
        if not pid.isdigit() or int(pid) in own or not run or (run_id and run.group(1) != run_id):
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
