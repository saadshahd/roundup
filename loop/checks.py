"""L82: a Builder PR head's required checks, and whether `main` fails the ones that failed there."""
import re

import orders

REQUIRED = ('pre', 'check', 'rules', 'review', 'critic')
SUMMARY_JOBS = ('check', 'check (draft)', 'lanes', 'pre')


def latest(pr):
    """The required checks' latest results on the PR's head, by name, as the rollup shows them. A check run counts once no
    run of its workflow is still going on that head, and only if it ended last of its name there: a newer run on the same
    head supersedes an older run's failure (L82)."""
    going = orders.running(pr)
    last = {}
    for check in pr.get('statusCheckRollup') or []:
        name = check.get('name') or check.get('context')
        if name in REQUIRED and check.get('workflowName') not in going and \
                (check.get('completedAt') or '') >= (last.get(name, {}).get('completedAt') or ''):
            last[name] = check
    return last


def lost(check):
    return (check.get('conclusion') or check.get('state')) == 'FAILURE'


def failed(pr):
    """The required checks, by name, whose latest result on the PR's head is a failure. A failed `pre` (the lints, L24)
    reads as `check`: one fix run answers either."""
    return list(dict.fromkeys('check' if name == 'pre' else name for name, check in latest(pr).items() if lost(check)))


def red_jobs(run):
    """{job name: its failed steps' names} for each job of Actions run `run` that failed, the jobs that only sum up the
    others (`SUMMARY_JOBS`) left out."""
    return {job['name']: {step['name'] for step in job['steps'] if step['conclusion'] == 'failure'}
            for job in orders.gh('api', f'repos/{{owner}}/{{repo}}/actions/runs/{run}/jobs?per_page=100')['jobs']
            if job['conclusion'] == 'failure' and job['name'] not in SUMMARY_JOBS}


def main_red(workflow):
    """`red_jobs` of the newest run of `workflow` on a push to `main` that passed or failed (a cancelled or skipped run
    says nothing): {} when it passed, None when there is none."""
    runs = orders.gh('api', f'repos/{{owner}}/{{repo}}/actions/workflows/{workflow}.yml/runs?branch=main&event=push&status=completed&per_page=10')
    return next((red_jobs(run['id']) for run in runs['workflow_runs'] if run['conclusion'] in ('success', 'failure')), None)


def outside_diff(pr):
    """Why the failure of a PR head's `pre` or `check` lies outside its diff, or '' when it may not: `main`'s newest ended
    run of each failed workflow fails every job the head's run failed, at the same steps, and the head's run failed a job
    other than a summary. No test is named, so a PR that breaks another test in the lane `main` breaks gets the match; the
    fix run it is spared is bounded by the PR's parks, as each waits for `main` to move and its checks then run again."""
    jobs = set()
    for workflow, check in latest(pr).items():
        if workflow not in ('pre', 'check') or not lost(check):
            continue
        run = re.search(r'/actions/runs/(\d+)', check.get('detailsUrl') or '')
        mine, theirs = red_jobs(run[1]) if run else {}, main_red(workflow)
        if not mine or theirs is None or any(job not in theirs or not steps <= theirs[job] for job, steps in mine.items()):
            return ''
        jobs |= set(mine)
    return f"`main` fails {', '.join(f'`{job}`' for job in sorted(jobs))} too." if jobs else ''
