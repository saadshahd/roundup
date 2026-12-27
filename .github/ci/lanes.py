#!/usr/bin/env python3
"""CI8179d: fails unless `plan` succeeded and every other job of NEEDS (`toJSON(needs)`), in a run of event EVENT, succeeded
or was skipped as planned: a skipped lane that `plan` selected fails, and so does a skipped lane this table does not name.

`SELECTED_BY` holds the `plan` output that starts each lane; `tools/release/main_jobs.py` fails a push that skipped a job of
`MAIN_ONLY`."""
import json
import os
import sys

SELECTED_BY = {'rust': 'rust_lanes', 'contracts': 'rust', 'observers': 'release', 'apple': 'rust', 'mac': 'mac', 'web': 'web',
               'chromium': 'chromium', 'first': 'first', 'install-line': 'install'}
MAIN_ONLY = ('cache', 'cache-sweep', 'bundle-build')


def allowed(lane, outputs, event):
    """Whether `lane` may be skipped in a run of `event` with these `plan` outputs. A dispatched run
    tests everything (CI5915a)."""
    if event == 'workflow_dispatch':
        return lane in (*MAIN_ONLY, 'first', 'daemon')
    if lane == 'daemon':
        return not outputs.get('web') or outputs.get('daemon_hit') == 'true'
    if event == 'pull_request' and lane in ('lanes', 'mac-clippy'):
        return True
    if lane == 'mac-clippy':
        return not outputs.get('rust')
    if lane == 'observers' and event != 'pull_request' and outputs.get('rust'):  # C9b measures every Rust push
        return False
    if lane == 'first' and event != 'pull_request':
        return True
    return lane in MAIN_ONLY or lane in SELECTED_BY and not outputs.get(SELECTED_BY[lane], '').strip()


def problems(needs, event):
    """One line per job that keeps `check` red."""
    plan = needs.get('plan', {'result': 'missing'})
    if plan['result'] != 'success':
        return [f'plan ended {plan["result"]}']
    outputs = plan.get('outputs', {})
    return [f'{lane} ended {need["result"]}' + (', though plan selected it' if need['result'] == 'skipped' else '')
            for lane, need in needs.items()
            if need['result'] != 'success' and not (need['result'] == 'skipped' and allowed(lane, outputs, event))]


if __name__ == '__main__':
    found = problems(json.loads(os.environ['NEEDS']), os.environ['EVENT'])
    for problem in found:
        print(f'::error::{problem}')
    sys.exit(bool(found))
