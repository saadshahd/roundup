#!/usr/bin/env python3
"""L23, L24, L79, L81, L82, L124: what GitHub Actions leaves to roundup around Builder runs: which Issues to build, how a run
ended, when a PR gets a fix run and how a review run's answer reaches the PR. Exit 4: GitHub could not be read or
written."""
import base64
import binascii
import json
import os
import re
import secrets
import subprocess
import sys
import tempfile
import time
import urllib.request
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
import carry  # noqa: E402
import deadline  # noqa: E402
import event_line  # noqa: E402
import image_tools  # noqa: E402
import orders  # noqa: E402
import push  # noqa: E402
import retired  # noqa: E402
import scorecard  # noqa: E402

ROOT = Path(__file__).resolve().parent.parent
NEEDS_USER = orders.NEEDS_USER
NEEDS_MAC = orders.NEEDS_MAC
# L79: the model that screens a build run's `ask` (`.agents/screen.md`), and the verdicts it gives.
SCREEN_MODEL = 'claude-haiku-5-5'
VERDICTS = ('user', 'mac', 'loop')
SCREEN_TRIES = 2
# L23: with the repository variable `CLAUDE_API` set, every Claude Code call runs on Claude API credit, signed in with the
# secret `ANTHROPIC_API_KEY` instead of the Max token. `--max-budget-usd` caps a call in dollars: a build or fix run
# `BUILD_BUDGET`; a screen (Haiku, three turns, no tools) `SCREEN_BUDGET`; a review and a design critic hold their model,
# turns, budget and `--effort` in `READ_ONLY` (the critic on Sonnet here, Opus on the Max token). The value of `CLAUDE_API`
# is the count of build and fix slots, which `slot_count` reads in place of `CODEX_RUNS`; a PR gets `API_ATTEMPTS` fix runs
# in place of `ATTEMPTS`.
BUILD_BUDGET = 3
SCREEN_BUDGET = 0.25
READ_ONLY = {'review': ('claude-sonnet-5-5', 60, 1.5, 'medium'), 'critic': ('claude-sonnet-5-5', 80, 3, 'high')}
BUILD_EFFORT = 'medium'
SCREEN_EFFORT = 'low'
# L23: the Codex `model_reasoning_effort` of a build or fix run (the Claude `BUILD_EFFORT`) and of a review or critic run.
CODEX_BUILD_EFFORT = BUILD_EFFORT
# L82: a conflict fix run resolves the files git marked and runs only their tests, so it thinks at a lower effort.
CODEX_CONFLICT_EFFORT = 'low'
CODEX_READ_ONLY_EFFORT = 'high'
API_ATTEMPTS = 2
READ_ONLY_TOOLS = 'Bash,Read,Glob,Grep,Skill'
SCREEN_SCHEMA = {'type': 'object', 'required': ['verdict', 'reason', 'preview'],
                 'properties': {'verdict': {'enum': list(VERDICTS)}, 'reason': {'type': 'string'}, 'preview': {'type': 'string'}}}
# L23: where claude-code-action trades the job's OIDC token for a Claude App token (its `src/github/token.ts`), and the
# rights `keep` asks for: a push, workflow files included, and a draft PR.
EXCHANGE = 'https://api.anthropic.com/api/github/github-app-token-exchange'
AUDIENCE = 'claude-code-github-action'
RIGHTS = {'contents': 'write', 'pull_requests': 'write', 'issues': 'write', 'workflows': 'write'}
# L23: a build or fix run's token holds `keep`'s rights and reads CI evidence.
RUN_RIGHTS = {**RIGHTS, 'actions': 'read', 'checks': 'read'}
# L23: build and fix runs start on Codex with the user's ChatGPT login and fall back to Claude Code with the Max token when
# it did no work. Neither App lends a workflow a token, so a run's commits name its engine's account and push with a Claude App
# token.
CLAUDE_MODEL = 'claude-sonnet-5-5'
CODEX_MODEL = 'gpt-6.1-sol'
CLAUDE_ACCOUNT = ('claude[bot]', '209825114+claude[bot]@users.noreply.github.com')
CODEX_ACCOUNT = ('chatgpt-codex-connector[bot]', '199175422+chatgpt-codex-connector[bot]@users.noreply.github.com')
# The items of Codex's `--json` event lines that a tool use leaves.
CODEX_TOOLS = {'command_execution', 'file_change', 'mcp_tool_call', 'web_search'}
# L81: a draft's `Stopped:` paragraph, from that line to the next blank one.
STOPPED = re.compile(r'^Stopped:.*(?:\r?\n.*\S.*)*', re.M)
# L82: a parked draft's `Parked:` paragraph, ending in the loop's `Main: <sha>` line; PARKS bounds its PARK comments.
PARKED = re.compile(r'^Parked:.*(?:\r?\n.*\S.*)*', re.M)
PARK = '<!-- fix-parked -->'
PARKS = 3
# The Issue a PR body's first `Refs`, `Closes` or `Fixes #<n>` line names.
LINKED = re.compile(r'^(?:Refs|Closes|Fixes) #(\d+)', re.M)
ATTEMPTS = 3
# L82: the PR comment that gives a Builder PR whose head review and the critic approved its ATTEMPTS again, once per PR;
# and how much of the cause that found no fix run left its Issue's strike quotes.
REVIVE = '<!-- fix-revive -->'
STRIKE_CAUSE_CAP = 200
# L82: causes about a PR's plumbing, not its work, start a fix run that posts no comment and counts no attempt: a conflict
# with `main`, and a `rules` failure whose every failed step checks PR shape (scenario ids).
# Actions history counts these runs, and past PLUMBING_RUNS of them on one PR the next such cause counts as any other.
PLUMBING = ('conflict', 'rules')
PLUMBING_STEPS = re.compile(r'rules\.sh scenario-ids\b')
PLUMBING_RUNS = 6
# L82: conflict fix runs on one PR since it opened or was last reopened; the next conflict closes the PR and its Issue is rebuilt.
CONFLICT_RUNS = 3
# L82, L120: a `rules` failure whose only failed step is this one is a merge that kept a stale side of a file.
MERGE_LOSS_STEP = re.compile(r'rules\.sh merge-loss\b')
# The Issue a build task's first line, `Work order: <url>/issues/<n>`, names.
WORK_ORDER = re.compile(r'\AWork order: \S+/issues/(\d+)')
# How long a reject a fix run answered awaits the next verdict before a fix run starts anyway (L82).
IDLE = 3 * 3600
# A review run whose model did no work (a usage limit) leaves `review` pending; pick reruns it this many times in all.
RERUNS = 6
# A passed `pre` this old with no `review` status means its review run died; younger, the review run may be starting.
STRANDED = 600
FAILED = '`{cause}` failed on this head. `gh pr checks {pr}` lists the failed run; `gh run view <id> --log-failed` shows why.'
CAUSES = {
    'check': FAILED, 'rules': FAILED,
    'review': 'The review run rejected this head; its findings are the last verdict below. Never answer by undoing the '
              "PR's whole change: `rules` fails a head with no net change against `main`. If you cannot meet the findings "
              'without dropping the work, leave a draft with a `Stopped:` line naming the finding and push nothing.',
    'critic': 'The design critic rejected this head (L103); its findings are the last `CRITIC:` comment below. Meet each '
              'finding, or the bar it names, without loosening `docs/design-system.md`, and meet each `NOTE:` line too: '
              'the notes are polish the critic raises once and never blocks on again.',
    'conflict': 'The PR conflicts with `main`. Run `git merge origin/main`, resolve only the files git lists as conflicted, '
                'and keep the behaviour of both sides. Then run only the test files among those files and '
                '`loop/rules.sh merge-loss`. Read no scenario and run no full lint: `pre` does that on the push.',
    'unfinished': 'The last run left this PR a draft without a `Stopped:` line: finish the work.',
    'parked': '`main` moved since this PR was parked: `merge_main.py merge` merges it and `builder.py unpark` marks the PR ready, with no model.',
}


call = orders.call


def comment(number, body):
    call('api', f'repos/{{owner}}/{{repo}}/issues/{number}/comments', '-f', f'body={body}')


def labels(number):
    return {label['name'] for label in orders.gh('api', f'repos/{{owner}}/{{repo}}/issues/{number}')['labels']}


def flag(number, why, label=NEEDS_USER):
    """Hold the Issue or PR once for whoever `label` (a key of `orders.WAITS`) names: add the label and a comment marked
    `<!-- needs-user -->` or `<!-- needs-mac -->` saying why, unless that label is already on."""
    if label in labels(number):
        return
    call('api', f'repos/{{owner}}/{{repo}}/issues/{number}/labels', '-f', f'labels[]={label}')
    comment(number, f'<!-- {label.removeprefix("flag:")} -->\n{why}')


def dispatch_fix(pr, head, cause):
    call('workflow', 'run', 'fix.yml', '-f', f'pr={pr}', '-f', f'head={head}', '-f', f'cause={cause}')


def role(name):
    """The prompt `.agents/<name>.md` beside this `loop/`."""
    return (ROOT / '.agents' / f'{name}.md').read_text()


def prompt(task, output, name='builder'):
    """Append the step output `prompt`: `.agents/<name>.md` (the Builder's unless a role is named), a `## Task` heading,
    then the task."""
    delimiter = 'PROMPT_' + secrets.token_hex(8)
    work = WORK_ORDER.match(task)
    if work and name == 'builder' and 'Open no PR' not in task:
        task = '\n\n'.join(part for part in (task.rstrip(), left_off(int(work[1]))) if part)
    with open(output, 'a') as out:
        out.write(f'prompt<<{delimiter}\n{role(name)}\n## Task\n\n{task.rstrip()}\n{delimiter}\n')


def left_off(issue):
    """L82: the paragraph that sends a build run to continue from the Issue's last Builder PR that used its fix runs and
    closed unmerged (its `<!-- fix-exhausted #<pr> -->` comment): its head, `refs/pull/<pr>/head`, and its last review and
    critic findings; '' when the Issue has none."""
    exhausted = orders.marked(issue, '<!-- fix-exhausted #')
    if not exhausted:
        return ''
    pr = int(re.match(r'<!-- fix-exhausted #(\d+) -->', exhausted[-1]['body'])[1])
    closed = orders.gh('pr', 'view', str(pr), '--json', 'state,mergedAt,url')
    if closed['state'] != 'CLOSED' or closed['mergedAt']:
        return ''
    findings = [c['body'] for marker in ('VERDICT:', 'CRITIC:') for c in orders.marked(pr, marker)[-1:]]
    return '\n\n'.join([
        f"Continue PR #{pr}, do not start over: it used its {fix_attempts()} fix runs and was closed unmerged ({closed['url']}). "
        f"Instead of starting from `origin/main`, create the branch named above from its head: `git fetch origin "
        f"pull/{pr}/head && git switch -c <that branch> FETCH_HEAD && git merge origin/main`, keeping the behaviour of both "
        f"sides. Its last verdicts follow; meet each finding, keep the work that stands, and name PR #{pr} in your PR body.",
        *findings])


def asked(answer):
    """The `ask` in a build run's JSON `answer`, stripped; '' for none."""
    return (json.loads(answer).get('ask') or '').strip() if answer.strip() else ''


def question(answer, branch):
    """What a run that worked asks the user (L79): the `Stopped:` paragraph of the open draft PR on `branch`, or, with no
    open PR there, the `ask` in the run's JSON `answer`; '' for none."""
    prs = orders.gh('pr', 'list', '--head', branch, '--state', 'open', '--json', 'isDraft,body')
    if not prs:
        return asked(answer)
    return stopped(prs[0]) if prs[0]['isDraft'] else ''


def screen_on_codex(ask):
    """`SCREEN_SCHEMA`'s answer to `ask` from Codex's `CODEX_MODEL`, signed in with `CODEX_AUTH`, in a read-only sandbox:
    the JSON text it gave, which may be no valid verdict."""
    home = codex_home(os.environ.get('CODEX_AUTH', ''), Path(tempfile.mkdtemp(dir=os.environ['RUNNER_TEMP'])))
    answer = home / 'answer.json'
    (home / 'schema.json').write_text(json.dumps(strict(SCREEN_SCHEMA)))
    run = subprocess.run(['codex', 'exec', '--json', '--model', CODEX_MODEL, '--sandbox', 'read-only',
                          '-c', f'model_reasoning_effort="{SCREEN_EFFORT}"', '--output-schema',
                          str(home / 'schema.json'), '--output-last-message', str(answer), '-'],
                         input=f'{role("screen")}\n## Ask\n\n{ask}\n', text=True, capture_output=True, timeout=300,
                         check=True, env={**os.environ, 'CODEX_HOME': str(home)})
    log_usage('screen', run.stdout.splitlines())
    return answer.read_text()


def screen(ask):
    """The screen's verdict on what a run asks the user (L79, `.agents/screen.md`), from Haiku or, with `CODEX_ONLY`
    set, from Codex: a dict of `verdict` (one of `VERDICTS`), `reason` and `preview`, or None when it gave no valid one
    in `SCREEN_TRIES` tries. Each failed try is logged."""
    for attempt in range(1, SCREEN_TRIES + 1):
        try:
            if os.environ.get('CODEX_ONLY') and not switched():
                verdict = json.loads(screen_on_codex(ask))
            else:
                out = subprocess.run(['claude', '-p', '--model', SCREEN_MODEL, '--tools', '', '--max-turns', '3',
                                      '--output-format', 'json', '--json-schema', json.dumps(SCREEN_SCHEMA),
                                      *api_flags(SCREEN_BUDGET, SCREEN_EFFORT)],
                                     input=f'{role("screen")}\n## Ask\n\n{ask}\n', text=True, capture_output=True,
                                     timeout=300, check=True, env=claude_env())
                result = json.loads(out.stdout)
                log_cost('screen', result.get('total_cost_usd'))
                verdict = result.get('structured_output')
        except (OSError, subprocess.SubprocessError, ValueError, AttributeError) as error:
            print(f'screen: try {attempt} gave no verdict: {error}', file=sys.stderr)
            continue
        if isinstance(verdict, dict) and verdict.get('verdict') in VERDICTS:
            return verdict
        print(f'screen: try {attempt} gave no valid verdict: {verdict!r}', file=sys.stderr)
    return None


def encode(verdict):
    """A screen `verdict` as a step output: base64, because GitHub drops an output holding a masked value and the
    Codex login's `{` and `}` lines are masked, so a JSON object never arrived (L79). '' for no verdict."""
    return base64.b64encode(json.dumps(verdict).encode()).decode() if verdict else ''


def decode(text):
    """The screen verdict `encode` wrote, or None when `text` is empty or holds no valid one."""
    try:
        verdict = json.loads(base64.b64decode(text, validate=True))
    except (binascii.Error, ValueError):
        return None
    return verdict if isinstance(verdict, dict) and verdict.get('verdict') in VERDICTS else None


def summarise(line):
    """Say `line` as a workflow warning and in the job's run summary, so a failure of the loop shows."""
    print(f'::warning::{line}')
    if path := os.environ.get('GITHUB_STEP_SUMMARY'):
        with open(path, 'a') as out:
            out.write(f'{line}\n')


def put(number, ask, verdict, run_url, back):
    """Send what a run asked the user where `screen`'s verdict says (L79): `loop` calls `back` with the screen's reason,
    `mac` holds Issue or PR `number` for an agent on the user's Mac, and `user` asks the user, preview first. With no
    verdict the question goes back to the loop like a `loop` verdict, and the run summary says so: the user is never
    asked unscreened."""
    if verdict is None:
        summarise(f'The screen gave no verdict after {SCREEN_TRIES} tries on #{number}, so the question went back to the loop: {run_url}')
        back('The screen gave no verdict, so a Builder settles the question itself.')
    elif verdict['verdict'] == 'loop':
        back(verdict['reason'])
    elif verdict['verdict'] == 'mac':
        flag(number, f"{verdict['preview']}\n\n{ask}", NEEDS_MAC)
    else:
        flag(number, f"{verdict['preview']}\n\n---\n\n{ask}")


def tool_use(event):
    """Whether one event of a run is its model using a tool: an assistant message holding a `tool_use` part
    (claude-code-action's execution file, Claude Code's `stream-json`) or a completed Codex item of `CODEX_TOOLS`."""
    if event.get('type') == 'assistant':
        return any(part.get('type') == 'tool_use' for part in event.get('message', {}).get('content', []))
    return event.get('item', {}).get('type') in CODEX_TOOLS


def worked(path):
    """A run worked when its model used a tool, read from claude-code-action's execution file (a JSON array) or the
    event lines of Claude Code or Codex; a usage limit or a setup failure leaves no tool use."""
    if not path or not Path(path).is_file():
        return False
    return any(map(tool_use, scorecard.events(Path(path).read_text())))


def app_token(rights=RIGHTS):
    """A fresh Claude App token for this job holding `rights`, traded for its OIDC token as claude-code-action does
    (L23), masked in the log."""
    request = urllib.request.Request(f"{os.environ['ACTIONS_ID_TOKEN_REQUEST_URL']}&audience={AUDIENCE}",
                                     headers={'Authorization': f"bearer {os.environ['ACTIONS_ID_TOKEN_REQUEST_TOKEN']}"})
    with urllib.request.urlopen(request, timeout=60) as response:
        oidc = json.load(response)['value']
    request = urllib.request.Request(EXCHANGE, data=json.dumps({'permissions': rights}).encode(), method='POST',
                                     headers={'Authorization': f'Bearer {oidc}', 'Content-Type': 'application/json'})
    with urllib.request.urlopen(request, timeout=60) as response:
        answer = json.load(response)
    token = answer.get('token') or answer.get('app_token')
    if not token:
        raise ValueError('the App token exchange answered no token')
    print(f'::add-mask::{token}')
    return token


def stream(command, prompt, events, env, account, rights=RUN_RIGHTS):
    """Run `command` on `prompt` as `account`, `git` and `gh` holding a fresh App token with `rights` (a run's, unless
    None: then they keep the job's own `GH_TOKEN`), writing its stdout lines to `events`, which the public step log shows
    only as each event's kinds and `event_line.label`s; revokes the App token after. Returns the exit code."""
    if rights is not None:
        name, email = account
        env = {**env, 'GH_TOKEN': app_token(rights), 'GIT_AUTHOR_NAME': name, 'GIT_AUTHOR_EMAIL': email,
               'GIT_COMMITTER_NAME': name, 'GIT_COMMITTER_EMAIL': email}
    try:
        if rights is not None:
            subprocess.run(['gh', 'auth', 'setup-git', '--hostname', 'github.com'], env=env, check=True, timeout=60)
        with open(events, 'w') as log, subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                                        text=True, env=env, start_new_session=True) as run:
            run.stdin.write(prompt)
            run.stdin.close()
            for line in deadline.lines(run, deadline.ends):
                log.write(line)
                log.flush()
                try:
                    event = json.loads(line)
                except ValueError:
                    event = {}
                if not isinstance(event, dict):
                    event = {}
                message, item = event.get('message', {}), event.get('item', {})
                content = message.get('content', []) if isinstance(message, dict) else []
                print(event.get('type', 'not an event'), item.get('type', '') if isinstance(item, dict) else '',
                      *event_line.parts(content), flush=True)
                if event.get('type') == 'error' and isinstance(message, str):  # why Codex failed; no tool output
                    print(f'::error::{message}', flush=True)
    finally:
        if rights is not None:
            subprocess.run(['gh', 'api', '-X', 'DELETE', '/installation/token'], env=env, timeout=60)
    return run.returncode


def answer_out(output, answer):
    """Append the step output `structured_output`, `answer`."""
    delimiter = 'ANSWER_' + secrets.token_hex(8)
    with open(output, 'a') as out:
        out.write(f'structured_output<<{delimiter}\n{answer}\n{delimiter}\n')


def switched():
    """Whether `CLAUDE_API` moves Claude Code onto API credit."""
    return bool(os.environ.get('CLAUDE_API'))


def api_flags(budget, effort):
    """The `claude` flags that cap a call at `budget` dollars and set its `effort`: none on the Max token."""
    return ['--max-budget-usd', str(budget), '--effort', effort] if switched() else []


def slot_count():
    """The build and fix slots: `CLAUDE_API` when set, which must be a positive integer, else `CODEX_RUNS` plus `CLAUDE_RUNS`."""
    given = os.environ.get('CLAUDE_API', '')
    if not given:
        return int(os.environ['CODEX_RUNS']) + int(os.environ.get('CLAUDE_RUNS') or 0)
    if not (given.isdigit() and int(given) > 0):
        raise SystemExit(f'::error::CLAUDE_API must be the positive number of build and fix slots, not {given!r}')
    return int(given)


def fix_attempts():
    """The fix runs a PR gets."""
    return API_ATTEMPTS if switched() else ATTEMPTS


def claude_env():
    """The environment for a `claude` process: `os.environ`, or with `CLAUDE_API` set the same without the Max token, even
    empty, which Claude Code would read as a login. Exits with an error annotation when `ANTHROPIC_API_KEY` is empty or a
    step still holds the Max token."""
    if not switched():
        return {**os.environ, **deadline.BASH_LIMITS}
    if not os.environ.get('ANTHROPIC_API_KEY'):
        raise SystemExit('::error::CLAUDE_API is set but the secret ANTHROPIC_API_KEY is empty')
    if os.environ.get('CLAUDE_CODE_OAUTH_TOKEN'):
        raise SystemExit('::error::CLAUDE_API is set but this step holds CLAUDE_CODE_OAUTH_TOKEN')
    return {**deadline.BASH_LIMITS, **{name: value for name, value in os.environ.items() if name != 'CLAUDE_CODE_OAUTH_TOKEN'}}


def log_line(line):
    """Say `line` in the log and as an item of the job summary."""
    print(line, file=sys.stderr, flush=True)
    if summary := os.environ.get('GITHUB_STEP_SUMMARY'):
        with open(summary, 'a') as out:
            out.write(f'- {line}\n')


def log_cost(label, cost):
    """One line of the log and the job summary for a Claude Code call's dollar `cost`, on API credit only."""
    if switched():
        log_line(f'cost of {label}: ' + (f'${cost:.4f}' if isinstance(cost, (int, float)) else 'not reported'))


def log_usage(label, lines):
    """One line of the log and the job summary for a Codex call's token use, summed over the `usage` of the
    `turn.completed` events among the JSON `lines` it printed: input, cached input and output tokens, and the cached share
    of the input."""
    usage = scorecard.turns(scorecard.events('\n'.join(lines)))
    total = {key: sum(turn.get(key, 0) for turn in usage) for key in ('input_tokens', 'cached_input_tokens', 'output_tokens')}
    share = f"{total['cached_input_tokens'] / total['input_tokens']:.0%}" if total['input_tokens'] else 'n/a'
    log_line(f"usage of {label}: input {total['input_tokens']}, cached input {total['cached_input_tokens']} ({share}), "
             f"output {total['output_tokens']}" if usage else f'usage of {label}: not reported')


def say_why(events):
    """Annotate as an error what a Claude Code run that used no tool said: the text of its assistant messages and the
    `subtype`, `is_error`, `result` and `errors` of its result event, each cut to 1000 characters. No token is in them: the
    log of `stream` prints only event kinds, so an authentication failure shows nowhere else."""
    said = [part.get('text', '') for event in events if event.get('type') == 'assistant'
            for part in event.get('message', {}).get('content', []) if part.get('type') == 'text']
    result = next((event for event in reversed(events) if event.get('type') == 'result'), {})
    why = {key: result.get(key) for key in ('subtype', 'is_error', 'result', 'errors')}
    print(f"::error::Claude Code did no work. It said {' | '.join(said)[:1000]!r}; its result: {str(why)[:1000]}", flush=True)


def claude(prompt, model, schema, output, rights=RUN_RIGHTS, budget=BUILD_BUDGET, effort=BUILD_EFFORT, flags=('--dangerously-skip-permissions',)):
    """L23: run `prompt` on Claude Code's `model` in this checkout, signed in with the Max token in
    `CLAUDE_CODE_OAUTH_TOKEN` or, with `CLAUDE_API` set, on API credit capped at `budget` dollars at `effort` (`claude_env`), answering
    the JSON Schema `schema` unless it is None. `flags` are the permission flags; `rights` is as `stream` reads it.
    Appends the step output `execution_file`, its event lines, before the run starts, then `structured_output` when it
    answered. Returns its exit code."""
    home = Path(os.environ['RUNNER_TEMP']) / 'claude'
    home.mkdir(mode=0o700)
    events = home / 'events.jsonl'
    with open(output, 'a') as out:
        out.write(f'execution_file={events}\n')
    command = ['claude', '-p', '--model', model, '--output-format', 'stream-json', '--verbose', *flags, *api_flags(budget, effort)]
    if schema is not None:
        command += ['--json-schema', schema]
    code = stream(command, prompt, events, claude_env(), CLAUDE_ACCOUNT, rights)
    seen = list(map(json.loads, events.read_text().splitlines()))
    results = [event for event in seen if event.get('type') == 'result']
    if not any(map(tool_use, seen)):
        say_why(seen)
    log_cost(model, results[-1].get('total_cost_usd') if results else None)
    if schema is not None and results and isinstance(results[-1].get('structured_output'), dict):
        answer_out(output, json.dumps(results[-1]['structured_output']))
    return code


def codex_directory():
    """The Codex state directory: retained for a boxd job, temporary on other runners."""
    return Path(os.environ.get('ROUNDUP_AGENT_MEMORY', os.environ['RUNNER_TEMP'])) / 'codex'


def codex_home(login, home):
    """Sign Codex in with the ChatGPT login `login` in the new directory `home`, outside the checkout so no commit takes
    it, and return `home`; raises ValueError when `login` is no ChatGPT login."""
    auth = json.loads(login or '{}')
    if auth.get('auth_mode') != 'chatgpt' or not auth.get('tokens'):
        raise ValueError('CODEX_AUTH holds no ChatGPT login: seed the CODEX_AUTH_JSON secret with `codex login`')
    # GitHub masks the whole secret, not each token inside it; stderr keeps the screen's stdout its verdict alone.
    for value in auth['tokens'].values():
        print(f'::add-mask::{value}', file=sys.stderr)
    home.mkdir(mode=0o700, exist_ok=True)
    (home / 'auth.json').write_text(login)
    memory = '\n[features]\nmemories = true\n\n[memories]\ngenerate_memories = true\nuse_memories = true\n' if os.environ.get('ROUNDUP_AGENT_MEMORY') else ''
    (home / 'config.toml').write_text('cli_auth_credentials_store = "file"\n' + memory + image_tools.codex_files(home))
    return home


def strict(schema):
    """The JSON Schema `schema` as OpenAI's structured outputs read it: every object closed and all its properties
    required, every enum typed."""
    if isinstance(schema, list):
        return [strict(part) for part in schema]
    if not isinstance(schema, dict):
        return schema
    schema = {key: strict(value) for key, value in schema.items()}
    if 'enum' in schema and 'type' not in schema:
        schema = {'type': 'string', **schema}
    if isinstance(schema.get('properties'), dict):
        schema = {**schema, 'required': list(schema['properties']), 'additionalProperties': False}
    return schema


def codex(login, prompt, model, schema, output, rights=RUN_RIGHTS, effort=CODEX_BUILD_EFFORT):
    """L23: run `prompt` on Codex's `model` in this checkout, signed in with the ChatGPT login `login`, answering the JSON
    Schema `schema` unless it is None. Appends the step output `execution_file`, Codex's event lines, before the run
    starts, so a run cut off still leaves them, then `structured_output`, its answer. `rights` is as `stream` reads it.
    Runs at the reasoning `effort` and logs its token use (`log_usage`). Returns Codex's exit code."""
    home = codex_home(login, codex_directory())
    events, answer = home / 'events.jsonl', home / 'answer.json'
    with open(output, 'a') as out:
        out.write(f'execution_file={events}\n')
    command = ['codex', 'exec', '--json', '--model', model, '--sandbox', 'danger-full-access',
               '-c', f'model_reasoning_effort="{effort}"', '--output-last-message', str(answer)]
    if schema is not None:
        (home / 'schema.json').write_text(json.dumps(strict(json.loads(schema)), separators=(',', ':')))
        command += ['--output-schema', str(home / 'schema.json')]
    code = stream([*command, '-'], prompt, events, {**os.environ, 'CODEX_HOME': str(home)}, CODEX_ACCOUNT, rights)
    log_usage(model, events.read_text().splitlines())
    if schema is not None and answer.is_file():
        answer_out(output, answer.read_text().strip())
    return code


def engine(prompt, schema, output, rights=RUN_RIGHTS, effort=CODEX_BUILD_EFFORT):
    """L23: run `prompt` on Codex or, in a run whose id modulo `slot_count()` is below `CLAUDE_RUNS`, on Claude Code, and when that model used no tool (a usage limit or a
    setup failure such as a broken ChatGPT login, as `worked` reads it, so the checkout is untouched), on the other. With `CLAUDE_API` set Codex never starts: Claude Code
    runs on API credit at once. The ChatGPT login leaves the environment first, so a Claude Code run's shell never holds it. With `CODEX_ONLY` set there is no Claude
    Code: a Codex run that did no work fails. `rights` is as `stream` reads it; `effort` is Codex's reasoning effort. Returns the exit code of the run that was last."""
    login = os.environ.pop('CODEX_AUTH', '')
    image_tools.sync_index()
    if switched():
        return claude(prompt, CLAUDE_MODEL, schema, output, rights)

    def codex_or_none():
        try:
            return codex(login, prompt, CODEX_MODEL, schema, output, rights, effort)
        except ValueError as error:  # a broken login is a setup failure: no tool use, so the other engine runs
            print(f'::error::Codex did not start: {error}')
            return 1

    engines = {'Claude Code': (lambda: claude(prompt, CLAUDE_MODEL, schema, output), Path(os.environ['RUNNER_TEMP']) / 'claude' / 'events.jsonl'),
               'Codex': (codex_or_none, codex_directory() / 'events.jsonl')}
    share = 0 if os.environ.get('CODEX_ONLY') else int(os.environ.get('CLAUDE_RUNS') or 0)
    first, second = ('Claude Code', 'Codex') if share and int(os.environ['GITHUB_RUN_ID']) % slot_count() < share else ('Codex', 'Claude Code')
    code = engines[first][0]()
    if worked(engines[first][1]):
        return code
    if os.environ.get('CODEX_ONLY'):
        print('::error::Codex did no work and CODEX_ONLY forbids Claude Code', file=sys.stderr)
        return code or 1
    print(f'engine: {first} did no work; falling back to {second}', file=sys.stderr)
    return engines[second][0]()


def keep(branch, issue, run_url):
    """L23: the action's App token lasts an hour and a run may not. Work the run left uncommitted
    is committed first. When the commits a run left on `branch` beyond `main` are not all on GitHub, or `issue` is still ready with no open PR from `branch`, push them with a fresh token and
    open a draft naming the Issue, which `built` hands to L81, then revoke the token."""

    push.save(branch, CLAUDE_ACCOUNT)

    def rev(ref):
        return subprocess.run(['git', 'rev-parse', '--verify', '--quiet', ref], text=True, capture_output=True,
                              timeout=60).stdout.strip()
    ahead = subprocess.run(['git', 'rev-list', '--count', f'refs/remotes/origin/main..refs/heads/{branch}'], text=True,
                           capture_output=True, timeout=60)
    if ahead.returncode or ahead.stdout.strip() == '0':
        print(f'{branch} holds no commit beyond main; nothing to keep')
        return
    # A push the run made moved its remote-tracking ref; a run that pushed and opened its PR needs no token.
    draft = issue is not None and not orders.gh('pr', 'list', '--head', branch, '--state', 'open', '--json', 'number') \
        and orders.queued(issue)
    if rev(f'refs/heads/{branch}') == rev(f'refs/remotes/origin/{branch}') and not draft:
        print(f'{branch} is on GitHub; nothing to keep')
        return
    # From here on `gh` acts with the fresh token.
    token = os.environ['GH_TOKEN'] = app_token()
    try:
        remote = f"https://x-access-token:{token}@github.com/{os.environ['GITHUB_REPOSITORY']}.git"
        push.land(remote, branch, CLAUDE_ACCOUNT)
        if not draft:
            return
        order = orders.gh('api', f'repos/{{owner}}/{{repo}}/issues/{issue}')
        ids = orders.field(order['body'] or '', 'Scenarios', '')
        # `.agents/data/pr.md`'s title and body lines, which the fix run finishing the draft keeps.
        print(call('pr', 'create', '--draft', '--base', 'main', '--head', branch, '--title',
                   f"{ids}: {order['title']}" if ids else order['title'], '--body',
                   f'Refs #{issue}\n' + (f'Scenarios: {ids}\n' if ids else '') + f'\nThe run {run_url} ended with these '
                   'commits and no open PR, so `keep` pushed them with a fresh App token and opened this draft (L23); a '
                   'fix run finishes it.'), end='')
    finally:
        call('api', '-X', 'DELETE', '/installation/token')


ATTACH_PER_COMMAND, ATTACH_MOST = 50, 12  # ATTACH_MOST: the captures a PR body holds, across every run
IMAGES = ('.png', '.jpg')


def attach(branch):
    """L23: attach the after-change captures under `artifacts/ux/<id>/` of the scenarios the open PR from `branch` names
    on its `Scenarios:` line, until its body holds `ATTACH_MOST`, 50 to a `gh pr edit --attach`; the directory also holds other scenarios' captures, untracked.
    The upload needs a user token, which only this call holds: `PR_ATTACH_TOKEN` is set on the step that runs it, after
    the model ends. Captures are evidence for people, so a failure here exits 1 and changes no PR."""
    base = push.worktree(branch)
    captures = sorted(path for pattern in ('*.png', '*.jpg', '*.webm', '*.mp4', '*.mov')
                      for path in (base / 'artifacts/ux').glob(f'**/{pattern}')
                      if 'base' not in path.parts and 'head' not in path.parts)
    if not captures:
        print('no captures to attach')
        return
    token = os.environ.get('PR_ATTACH_TOKEN', '')
    if not token:
        print('::error::PR_ATTACH_TOKEN is not set; captures not attached')
        sys.exit(1)
    prs = orders.gh('pr', 'list', '--head', branch, '--state', 'open', '--json', 'number,body')
    if not prs:
        print(f'::error::captures not attached: {branch} has no open PR')
        sys.exit(1)
    number, body = str(prs[0]['number']), prs[0]['body'] or ''
    ids, room = re.split(r'[,\s]+', orders.field(body, 'Scenarios', '')), max(0, ATTACH_MOST - body.count('https://github.com/user-attachments/assets/'))
    files = [path for path in captures if path.relative_to(base / 'artifacts/ux').parts[0] in ids and 'before' not in path.stem][:room]
    if not files:
        print('no captures to attach')
        return
    for start in range(0, len(files), ATTACH_PER_COMMAND):
        # gh rejects alt text on a video.
        flags = [flag for path in files[start:start + ATTACH_PER_COMMAND]
                 for flag in ('--attach', f'{path}#{path.parent.name}/{path.stem}' if path.suffix in IMAGES else str(path))]
        subprocess.run(['gh', 'pr', 'edit', number, *flags], check=True, timeout=300, env={**os.environ, 'GH_TOKEN': token})


def busy():
    """Issues whose `build #<issue> / build` job (`build #<issue>` before build-issue.yml) has not completed in any
    unfinished build.yml run; its `after` job holds no slot."""
    issues = set()
    for status in ('requested', 'pending', 'waiting', 'queued', 'in_progress'):
        runs = orders.gh('api', f'repos/{{owner}}/{{repo}}/actions/workflows/build.yml/runs?status={status}&per_page=100')
        for run in runs['workflow_runs']:
            for job in orders.gh('api', f'repos/{{owner}}/{{repo}}/actions/runs/{run["id"]}/jobs?per_page=100')['jobs']:
                match = re.fullmatch(r'build #(\d+)(?: / build)?', job['name'])
                if match and job['status'] != 'completed':
                    issues.add(int(match[1]))
    return issues


def live_fixes():
    """Fix runs that have not ended, including runs waiting on a branch."""
    return [run for status in ('queued', 'in_progress', 'pending', 'waiting', 'requested')
            for page in orders.gh('api', '--paginate', '--slurp',
                                  f'repos/{{owner}}/{{repo}}/actions/workflows/fix.yml/runs?status={status}&per_page=100')
            for run in page['workflow_runs']]


def fixing(run_id=None):
    """(PR, run id) for each fix run other than `run_id` that is `in_progress` and whose `fix-run` model job has not ended;
    the PR is None for a run that names none. A run still `pending` behind its PR's `fix-<pr>` concurrency group holds
    no slot (`fix_prs` names its PR)."""
    held = []
    for run in live_fixes():
        if run['id'] == run_id or run['status'] != 'in_progress':
            continue
        jobs = orders.gh('api', f"repos/{{owner}}/{{repo}}/actions/runs/{run['id']}/jobs?per_page=100")['jobs']
        if not any(job['name'] == 'fix-run' and job['status'] == 'completed' for job in jobs):
            number = re.match(r'Fix PR #(\d+):', run['display_title'])
            held.append((int(number[1]) if number else None, run['id']))
    return held


def fix_prs():
    """The PRs with a live fix run, pending or not: none gets a second."""
    return {int(number[1]) for run in live_fixes() if (number := re.match(r'Fix PR #(\d+):', run['display_title']))}


def codex_slots(most, fixes):
    """The Issues build jobs hold and the PRs `fixes` (as `fixing` lists them) hold, and how many of `most` Codex slots
    stay free: each queued or running build job and each in-progress fix run holds one, so a fix run frees its slot when its
    model job ends, as a build job does (L23). Issue and PR numbers never collide."""
    issues = busy()
    return issues | {pr for pr, _ in fixes if pr}, most - len(issues) - len(fixes)


def choose(rows, taken, free):
    """L96 repair entries for invalid orders, then ready rows, no build job holding either, at most `free` of them."""
    broken = [dict(issue=row['issue'], slug=f"repair-{row['issue']}", repair=True) for row in orders.invalid(rows)
              if row['issue'] not in taken and not row['flagged'] and not row.get('held')]
    ready = [dict(issue=row['issue'], slug=row['slug']) for row in rows if row['state'] == 'ready' and row['issue'] not in taken]
    return (broken + ready)[:max(0, free)]


def failed(pr):
    """The required checks, by name, whose latest result on the PR's head is a failure. A check run counts once no run of
    its workflow is still going on that head, and only if it ended last of its name there: a newer run on the same head
    supersedes an older run's failure (L82). A failed `pre` reads as `check`."""
    going = orders.running(pr)
    last = {}
    for check in pr.get('statusCheckRollup') or []:
        name = check.get('name') or check.get('context')
        if name in ('pre', 'check', 'rules', 'review', 'critic') and check.get('workflowName') not in going and \
                (check.get('completedAt') or '') >= (last.get(name, {}).get('completedAt') or ''):
            last[name] = check
    # A failed `pre` (the lints, L24) is a `check` cause: one fix run answers either.
    return list(dict.fromkeys('check' if name == 'pre' else name for name, check in last.items()
                              if (check.get('conclusion') or check.get('state')) == 'FAILURE'))


def stopped(pr, start=STOPPED):
    """The PR body's paragraph `start` matches, from that line to the next blank one: by default its `Stopped:` paragraph,
    the question its Builder ended on for the user; '' for none."""
    found = start.search(pr['body'] or '')
    return found[0].strip() if found else ''


def parked(pr):
    """The PR body's `Parked:` paragraph: why it waits for `main` to move (L82); '' for none."""
    return stopped(pr, PARKED)


def repairs(prs, now, taken=frozenset(), main=''):
    """(pr, head, cause) for each open Builder PR that needs a fix run: a conflict, a failed required check, a parked draft
    whose `Main:` line names another head than `main` (L82), or a draft without a `Stopped:` or `Parked:` line whose Issue
    no build job and which no fix run holds (`taken`, as `codex_slots` reads it)."""
    due = []
    for pr in prs:
        if not pr['headRefName'].startswith('build/') or pr['isCrossRepository']:
            continue
        if pr['isDraft'] and (held := parked(pr)):
            if orders.field(held, 'Main', '') != main:
                due.append((pr['number'], pr['headRefOid'], 'parked'))
        elif pr['isDraft']:
            if not stopped(pr) and not taken & set(related(pr)):
                due.append((pr['number'], pr['headRefOid'], 'unfinished'))
        elif pr['mergeable'] == 'CONFLICTING':
            due.append((pr['number'], pr['headRefOid'], 'conflict'))
        elif causes := failed(pr):
            due.append((pr['number'], pr['headRefOid'], causes[0]))
    return due


def related(pr):
    """The numbers of PR `pr` and the Issue its body links."""
    linked = LINKED.search(pr['body'] or '')
    return [pr['number'], *([int(linked[1])] if linked else [])]


def review_runs(pr, state, context='review'):
    """Ids of the runs behind the PR head's `review` (or, for L103, `critic`) status in `state` (`PENDING`, `FAILURE`, ...)."""
    return [check['targetUrl'].rstrip('/').rsplit('/', 1)[1] for check in pr.get('statusCheckRollup') or []
            if check.get('context') == context and check.get('state') == state]

def unreviewed(prs):
    """(pr, run id) for each ready PR whose `review` or `critic` status is pending: its run did no model work. A Dependabot
    PR is left out: its runs get no secrets, so no rerun can do model work."""
    return [(pr['number'], run) for pr in prs if not pr['isDraft'] and not pr['headRefName'].startswith('dependabot/')
            for context in ('review', 'critic') for run in review_runs(pr, 'PENDING', context)]


def rerun_review(pr, run):
    """Rerun an ended review or critic run that did no model work; after RERUNS attempts, ask the user instead."""
    state = orders.gh('run', 'view', run, '--json', 'status,attempt,url')
    if state['status'] != 'completed':
        return
    if state['attempt'] >= RERUNS:
        flag(pr, f"The run {state['url']} used its {RERUNS} attempts and the PR's head still has no finished review or critic "
                 'verdict: a usage limit or a setup failure. Rerun it from that page once it can work.')
        return
    call('run', 'rerun', run)


def stranded(prs, now, going=frozenset()):
    """(pr, `pre` run id) for each ready same-repository PR, no run going on it or its branch (`going`), whose `pre` passed STRANDED+
    seconds ago with no `review` status (or `critic`, under `apps/desktop/src/`): rerunning `pre` restarts the dead run."""
    found = []
    for pr in prs:
        if pr['isDraft'] or pr['isCrossRepository'] or pr['headRefName'].startswith('dependabot/') or pr['headRefName'] in going or orders.running(pr):
            continue
        checks = pr.get('statusCheckRollup') or []
        passed = [check for check in checks if check.get('name') == 'pre' and check.get('conclusion') == 'SUCCESS'
                  and orders.created(check['completedAt']) <= now - STRANDED]
        contexts = {check['context'] for check in checks if check.get('context')}
        if passed and ('review' not in contexts or ('critic' not in contexts and orders.touches_desktop(pr['number']))):
            found.append((pr['number'], re.search(r'/runs/(\d+)', passed[0]['detailsUrl'])[1]))
    return found


def pick(most):
    """Start the fix runs open Builder PRs need, ready PRs before drafts, while any of `most` Codex slots is free; rerun
    review runs that did no model work; then print the build matrix for the slots left as JSON."""
    prs = orders.gh('pr', 'list', '--state', 'open', '--limit', '200', '--json',
                    'number,headRefName,headRefOid,isDraft,isCrossRepository,mergeable,body,statusCheckRollup')
    taken, free = codex_slots(most, fixing())
    main = main_head() if any(pr['isDraft'] and parked(pr) for pr in prs) else ''
    due = repairs(sorted(prs, key=lambda pr: pr['isDraft']), time.time(), taken, main)
    queued = fix_prs() if due else set()
    for pr, head, cause in due:
        if pr in queued:
            print(f'Fix for PR #{pr} ({cause}) waits: a fix run for it is already live.', file=sys.stderr)
            continue
        if free < 1:
            print(f'Fix for PR #{pr} ({cause}) waits: build jobs and fix runs hold all {most} Codex slots.', file=sys.stderr)
            continue
        dispatch_fix(pr, head, cause)
        free -= 1
    try:
        reruns = unreviewed(prs) + stranded(prs, time.time(), orders.reviewing())
    except subprocess.CalledProcessError as error:  # reading a PR's files must not stop the build matrix
        print(f'::error::Finding review runs to rerun failed: {error}', file=sys.stderr)
        reruns = unreviewed(prs)
    for pr, run in reruns:
        try:
            rerun_review(pr, run)
        except subprocess.CalledProcessError as error:  # one PR's rerun or ask must not stop the build matrix
            print(f'::error::Rerun of review run {run} on PR #{pr} failed: {error}', file=sys.stderr)
    rows = orders.read_orders()
    print(orders.count_invalid(rows), file=sys.stderr)
    if broken := orders.invalid(rows):
        print('invalid orders: ' + ', '.join(f"#{row['issue']}" for row in broken), file=sys.stderr)
    print(json.dumps(choose(rows, taken, free)))


def changed_scenarios(pr, head):
    """Ids, in file order, of the scenarios PR `pr`'s diff adds or changes: the heading above each changed line of a
    `scenarios/*.md` file at `head`. A deleted heading is a retired scenario and names none."""
    touched, path, hunk, at = {}, None, False, 0
    for line in call('pr', 'diff', str(pr), '--allow-escape-sequences').splitlines():
        if line.startswith('diff --git'):
            path, hunk = None, False
        elif found := re.fullmatch(r'\+\+\+ b/(scenarios/[^/]+\.md)', line):
            path = found[1]
        elif found := re.match(r'@@ -\d+(?:,\d+)? \+(\d+)', line):
            hunk, at = True, int(found[1])
        elif path and hunk and line.startswith('+'):
            touched.setdefault(path, []).append(at)
            at += 1
        elif path and hunk and line.startswith('-'):
            if not orders.HEADING.match(line[1:]):
                touched.setdefault(path, []).append(max(at - 1, 1))
        elif path and hunk:
            at += 1
    ids = []
    for path, numbers in touched.items():
        text = call('api', f'repos/{{owner}}/{{repo}}/contents/{path}?ref={head}', '-H',
                    'Accept: application/vnd.github.raw').splitlines()
        for number in sorted(set(numbers)):
            above = [m[1] for line in reversed(text[:number]) if (m := orders.HEADING.match(line))][:1]
            ids += [i for i in above if i not in ids]
    return ids


def issue_of(branch):
    """The Issue whose work Key names `build/<key>`, or None. A Key needs no dependency or strike read."""
    return next((row['issue'] for row in orders.classify(orders.list_issues(), {}, []) if row['slug'] and f"build/{row['slug']}" == branch), None)


def link(pr, issue=None):
    """L82: the loop writes PR `pr`'s `Closes #<issue>` when `orders.delivers` finds all the Issue's work in it, else
    `Refs #<issue>`, and its `Scenarios:` line, never the Builder: the Issue is `issue`, else the one the branch's work Key
    names, else the one the body links; `Scenarios:` is the Issue's line, else the diff's scenarios. A wrong or missing
    line is replaced in place; `Closes` or `Fixes` naming the Issue stays, `Refs` becomes `Closes`. Returns the PR with its new body."""
    body = original = pr['body'] or ''
    found = LINKED.search(body)
    issue = issue or issue_of(pr['headRefName']) or (int(found[1]) if found else None)
    ids = ''
    if issue is None:
        print(f"PR #{pr['number']} names no Issue and no work Key finds one; no Closes or Refs line to write", file=sys.stderr)
    else:
        verb = 'Closes' if orders.delivers(pr['number'], target := orders.gh('api', f'repos/{{owner}}/{{repo}}/issues/{issue}')) else 'Refs'
        verb = 'Refs' if verb == 'Closes' and orders.awaits_mac(target) and flag(issue, f"PR #{pr['number']} delivers the build; its `Done when` still needs a Mac observation.", NEEDS_MAC) is None else verb
        if not found or int(found[1]) != issue or (verb == 'Closes' and found[0].startswith('Refs')):
            body = f"{verb} #{issue}\n{re.sub(r'^(?:Refs|Closes|Fixes):? #?\d+.*\n?', '', body, count=1, flags=re.M)}"
        ids = orders.field(target['body'] or '', 'Scenarios', '')
    ids = ids or ', '.join(changed_scenarios(pr['number'], pr['headRefOid']))
    if ids and (line := f'Scenarios: {ids}') not in body.splitlines():
        body = re.sub(r'^Scenarios:.*\n?', '', body, count=1, flags=re.M)
        body = re.sub(r'^((?:Refs|Closes|Fixes) #\d+.*)$', lambda m: f'{m[1]}\n{line}', body, count=1, flags=re.M) if LINKED.search(body) else f'{line}\n{body}'
    if body != original:
        call('api', '-X', 'PATCH', f"repos/{{owner}}/{{repo}}/pulls/{pr['number']}", '-f', f'body={body}')
    return dict(pr, body=body)


def ended(pr, verdict, run_url):
    """After a run that worked: a draft's `Stopped:` question goes where its screen `verdict` says (`put`), one the screen
    sends back resumes (`resume`), another gets a fix run; a ready PR keeps what its run armed (L46): this job's token can't."""
    if not pr['isDraft']:
        return
    if ask := stopped(pr):
        put(pr['number'], ask, verdict, run_url, lambda reason: resume(pr, ask, reason, run_url))
    else:
        dispatch_fix(pr['number'], pr['headRefOid'], 'unfinished')


def resume(pr, ask, reason, run_url):
    """Send a draft whose `Stopped:` question the screen sent back to the loop (L81) back to work: that paragraph becomes
    the question and the screen's reason, so the draft no longer counts as stopped and the next fix run reads both; a
    comment keeps the same record, and an `unfinished` fix run starts (L82 bounds the tries)."""
    sent = (f"The run {run_url} stopped on: {ask.removeprefix('Stopped:').strip()}\n\n"
            f'The screen sent it back to the loop: {reason}')
    body = STOPPED.sub(lambda _: sent, pr['body'], count=1)
    call('api', '-X', 'PATCH', f"repos/{{owner}}/{{repo}}/pulls/{pr['number']}", '-f', f'body={body}')
    comment(pr['number'], sent)
    dispatch_fix(pr['number'], pr['headRefOid'], 'unfinished')


def built(issue, slug, ran, answer, run_url, verdict=None, measured=''):
    """After a build run: hand its PR on, or settle the Issue it left. A run that made no tool call (`ran` false)
    records nothing. With no open PR, an Issue a person closed, one closed after its `build/<slug>` PR merged, or one a
    dependency, PR or label of `orders.WAITS` holds, records nothing; one a bot closed otherwise reopens; an `ask` in the
    run's `answer` (JSON) goes where its screen `verdict` says (`put`); one still ready is struck. An open PR's
    `Stopped:` question goes where `verdict` says too (`ended`). The run's `measured` row goes to the PR's scorecard (L124)."""
    ask = asked(answer)
    if not ran:
        print('the run made no tool call; nothing to record')
        return
    if slug == f'repair-{issue}':
        # L96: a repair run opens no PR; it failed when the Issue still does not parse.
        current = orders.gh('api', f'repos/{{owner}}/{{repo}}/issues/{issue}')
        if current['state'] == 'open' and not orders.waits(current):
            try:
                orders.check(current['body'] or '')
            except ValueError as error:
                strike(issue, f'The repair run {run_url} left the order unreadable: {error}.')
        return
    prs = orders.gh('pr', 'list', '--head', f'build/{slug}', '--state', 'open', '--json',
                    'number,headRefName,headRefOid,isDraft,body')
    if prs:
        scorecard.add(prs[0]['number'], measured, 'build', 'draft' if prs[0]['isDraft'] else 'PR open', run_url, summarise)
        ended(link(prs[0], issue), verdict, run_url)
        return
    current = orders.gh('api', f'repos/{{owner}}/{{repo}}/issues/{issue}')
    if current['state'] == 'closed':
        if slug.startswith('stall-') or (current.get('closed_by') or {}).get('type') != 'Bot' or orders.gh('pr', 'list', '--head', f'build/{slug}', '--state', 'merged', '--json', 'number') or retired.settled(current, ROOT):
            print(f'#{issue} closed by a person or after its build/{slug} PR merged; nothing to record')
            return
        call('issue', 'reopen', str(issue))
    elif held := orders.waits(current):
        print(f'#{issue} waits on {orders.WAITS[held[0]]}; nothing to record')
        return
    elif ask:
        put(issue, ask, verdict, run_url, lambda reason: strike(
            issue, f'The build run {run_url} asked: {ask}\n\nThe screen sent it back to the loop: {reason}'))
        return
    elif not orders.queued(issue):
        print(f'#{issue} is no longer ready; nothing to record')
        return
    strike(issue, f'The build run {run_url} ended with no PR, no settled Issue and no ask.')


def strike(issue, why):
    """Record one failed try on the Issue, which L34 cools down. The strike that makes `orders.ASK_STRIKES` in a day asks
    the user (L79), listing the first line of each of that day's strikes; while the label is on, later ones ask nothing."""
    comment(issue, f'{orders.STRIKE}\n{why}')
    struck = orders.marked(issue, orders.STRIKE, time.time() - orders.DAY)
    if len(struck) >= orders.ASK_STRIKES:
        flag(issue, f'This Issue was struck {len(struck)} times in 24 hours, so the loop holds it. Decide how it goes on '
                    f'(change the order, split it or close it), then remove `{NEEDS_USER}`. The strikes, oldest first:\n\n'
                    + '\n'.join('- ' + (c['body'].removeprefix(orders.STRIKE).strip().splitlines() or ['no reason'])[0]
                                 for c in struck))


def view(pr):
    return orders.gh('pr', 'view', str(pr), '--json',
                     'number,url,state,createdAt,headRefOid,headRefName,isDraft,isCrossRepository,body,statusCheckRollup')


def started(attempt):
    """When the fix run an attempt comment links began, or None when its run is not readable."""
    run = re.search(r'/runs/(\d+)', attempt)
    began = (orders.gh('api', f'repos/{{owner}}/{{repo}}/actions/runs/{run[1]}') if run else {}).get('run_started_at')
    return orders.created(began) if began else None


def rules_failed_only(current, steps):
    """True when the PR head's latest `rules` failure has failed steps, every one matching the pattern `steps`."""
    check = max((c for c in current.get('statusCheckRollup') or [] if c.get('name') == 'rules'),
                key=lambda c: c.get('completedAt') or '', default=None)
    if not check or check.get('conclusion') != 'FAILURE':
        return False
    job = re.search(r'/job/(\d+)', check.get('detailsUrl') or '')
    if not job:
        return False
    ran = orders.gh('api', f'repos/{{owner}}/{{repo}}/actions/jobs/{job[1]}')['steps']
    return (bad := [step['name'] for step in ran if step['conclusion'] == 'failure']) != [] and \
        all(steps.search(name) for name in bad)


def plumbing_runs(pr, opened, run_id, causes=PLUMBING):
    """How many fix runs other than `run_id` answered one of `causes` on PR `pr` since `opened`, read from Actions
    history: a run counts once its `fix-run` job started."""
    title = re.compile(rf"Fix PR #{pr}: (?:{'|'.join(causes)})\Z")
    runs = [run for page in orders.gh('api', f'repos/{{owner}}/{{repo}}/actions/workflows/fix.yml/runs?created=%3E%3D{opened}&per_page=100',
                                      '--paginate', '--slurp')
            for run in page['workflow_runs'] if run['id'] != run_id and title.match(run['display_title'])]
    return sum(any(job['name'] == 'fix-run' and job['conclusion'] in ('success', 'failure')
                   for job in orders.gh('api', f"repos/{{owner}}/{{repo}}/actions/runs/{run['id']}/jobs?per_page=100")['jobs'])
               for run in runs)


def git(*args):
    """`git <args>` as the Claude App's account, since a merge needs a committer even before it commits."""
    name, email = CLAUDE_ACCOUNT
    return subprocess.run(['git', '-c', f'user.name={name}', '-c', f'user.email={email}', *args], text=True, capture_output=True, timeout=3600)


def restarted(pr):
    """When the PR's fix runs last started over, else 0: its last reopen or `REVIVE` comment. The fix runs before it no
    longer count (L82)."""
    events = orders.gh('api', f'repos/{{owner}}/{{repo}}/issues/{pr}/events?per_page=100', '--paginate', '--slurp')
    return max([orders.created(e['created_at']) for page in events for e in page if e['event'] == 'reopened'] +
               [orders.created(c['created_at']) for c in orders.marked(pr, REVIVE)], default=0)


def approved(current, marker):
    """Whether the last `marker` comment (`VERDICT:` or `CRITIC:`) on the PR's diff as its head holds (`carry.stands_for`) approves."""
    for note in reversed(orders.marked(current['number'], marker)):
        if carry.stands_for(current['headRefOid'], orders.field(note['body'], 'Head', ''), marker):
            return note['body'].startswith(f'{marker} approve')
    return False


def cleared(current):
    """L82: whether review and, for a PR that changes `apps/desktop/src/`, the design critic approved the PR's head."""
    return approved(current, 'VERDICT:') and (not orders.touches_desktop(current['number']) or approved(current, 'CRITIC:'))


def main_head():
    """The commit `main` points at."""
    return orders.gh('api', 'repos/{owner}/{repo}/git/ref/heads/main')['object']['sha']


def park(current, why):
    """L82: hold a Builder PR as a draft until `main` moves: keep the `Parked:` paragraph its run wrote, or write one saying
    `why`, end it with a `Main:` line naming main's head, post a PARK comment and mark the PR a draft. `pick` dispatches
    cause `parked` once `main` moves."""
    pr, main = current['number'], main_head()
    held = parked(current)
    text = re.sub(r'\nMain: \S+$', '', held or f'Parked: {why}') + f'\nMain: {main}'
    body = current['body'] or ''
    body = PARKED.sub(lambda _: text, body, count=1) if held else f'{body.rstrip()}\n\n{text}\n'
    call('api', '-X', 'PATCH', f'repos/{{owner}}/{{repo}}/pulls/{pr}', '-f', f'body={body}')
    comment(pr, f"{PARK}\nHead: {current['headRefOid']}\nMain: {main}\n\n{text.splitlines()[0]}")
    if not current['isDraft']:
        call('pr', 'ready', str(pr), '--undo')


def unpark(pr):
    """L82: send a parked draft whose `main` moved back to its checks, after `merge_main.py merge` and `keep` pushed the merge: drop
    its `Parked:` paragraph, mark it ready and arm auto-merge with a fresh App token, whose events start `pre` (L24) where a
    GitHub token's start none. A PR no longer parked is left as it is."""
    current = view(pr)
    if not (current['isDraft'] and parked(current)):
        print(f'PR #{pr} is not a parked draft; nothing to unpark')
        return
    body = re.sub(r'\n{3,}', '\n\n', PARKED.sub('', current['body'], count=1)).strip() + '\n'
    os.environ['GH_TOKEN'] = app_token()
    try:
        call('api', '-X', 'PATCH', f'repos/{{owner}}/{{repo}}/pulls/{pr}', '-f', f'body={body}')
        call('pr', 'ready', str(pr))
        try:
            call('pr', 'merge', str(pr), '--auto', '--merge')
        except subprocess.CalledProcessError as error:  # a conflict refuses it; the conflict fix run arms it (L82)
            print(f'::warning::PR #{pr} is ready but auto-merge was refused: {error}', file=sys.stderr)
    finally:
        call('api', '-X', 'DELETE', '/installation/token')


def revive(current, cause):
    """L82: give a Builder PR out of fix runs its ATTEMPTS again, once per PR, when its head is `cleared`: post a `REVIVE`
    comment naming the head and `cause`. Whether it did."""
    pr, head = current['number'], current['headRefOid']
    if orders.marked(pr, REVIVE) or not cleared(current):
        return False
    comment(pr, f'{REVIVE}\nHead: {head}\n\nThis PR used its {fix_attempts()} fix runs, but review and the design critic '
                f'approved this head, so it stays open once more: its fix runs count again from here, starting with this '
                f'run for `{cause}`. A second time out of fix runs closes it.')
    return True


def fix_task(pr, head, cause, run_id=0, output=None):
    """The fix run's task, or None when the PR moved past `head`, is not a Builder PR, no longer fails a `check` or
    `rules` cause there, or used its ATTEMPTS since it was last reopened. A plumbing cause (L82) is exempt from ATTEMPTS and writes `plumbing=true`
    to the step output file `output`, so its run posts no attempt."""
    current = view(pr)
    if current['state'] != 'OPEN' or current['headRefOid'] != head or not current['headRefName'].startswith('build/'):
        return None
    held = parked(current) if current['isDraft'] else ''
    if (cause == 'parked') != bool(held) or (held and orders.field(held, 'Main', '') == main_head()):
        # A parked draft gets only its `parked` run, once `main` moved; any other PR gets none.
        return None
    if cause in ('check', 'rules') and cause not in failed(current):
        # A newer run on this head superseded the failure, or is still going and will decide.
        return None
    if cause == 'conflict' and plumbing_runs(pr, time.strftime('%Y-%m-%dT%H:%M:%SZ', time.gmtime(
            max(orders.created(current['createdAt']), restarted(pr)))), run_id, ('conflict',)) >= CONFLICT_RUNS:
        # The conflict keeps coming back: a fresh build from main costs less than a fourth merge. Its Issue stays open.
        call('pr', 'close', str(pr), '--comment', f'Rebuilt fresh from main after {CONFLICT_RUNS} conflict fixes.', '--delete-branch')
        return None
    plumbing = cause == 'parked' or cause in PLUMBING and (cause == 'conflict' or rules_failed_only(current, PLUMBING_STEPS)) and \
        plumbing_runs(pr, current['createdAt'], run_id) < PLUMBING_RUNS
    # L120: `merge_main.py restore` may repair it before any model runs; it counts no attempt (`fixed` sees no model work).
    merge_loss = cause == 'rules' and rules_failed_only(current, MERGE_LOSS_STEP)
    if output:
        with open(output, 'a') as out:
            out.write('plumbing=true\n' * plumbing + 'merge_loss=true\n' * merge_loss)
    attempts = orders.marked(pr, '<!-- fix-attempt -->', restarted(pr))
    verdicts = orders.marked(pr, 'VERDICT:')
    # A fix run answers only the rejects posted before it began: one posted while it ran is still open.
    answered = (started(attempts[-1]['body']) or orders.created(attempts[-1]['created_at'])) if attempts else 0
    if cause == 'review' and verdicts and answered > orders.created(verdicts[-1]['created_at']) and \
            time.time() - answered < IDLE:
        # A fix run answered the last reject, and its push or `fixed` starts a new review: that verdict decides, not the old one.
        return None
    criticisms = orders.marked(pr, 'CRITIC:')
    if cause == 'critic' and not carry.open_reject(head, criticisms, answered):
        # The head moved, or a fix run answered this reject: its next critic run decides.
        return None
    if len(attempts) >= fix_attempts() and not plumbing and not revive(current, cause):
        if cleared(current) and len(orders.marked(pr, PARK, restarted(pr))) < PARKS:
            park(current, f'it used its {fix_attempts()} fix runs, last on `{cause}`, but review and the design critic '
                          'approved this head, so it waits for `main` to move instead of closing.')
        else:
            exhaust(current, attempts, verdicts, cause)
        return None
    findings = [c['body'] for c in {'review': verdicts, 'critic': criticisms}.get(cause, [])][-1:]
    return '\n\n'.join([f"Fix PR #{pr} on branch `{current['headRefName']}`, head {head}. " +
                        CAUSES[cause].format(cause=cause, pr=pr), *findings,
                        'Push to that branch. End as `.agents/builder.md` says: a ready PR with auto-merge armed, or a '
                        'draft with a `Stopped:` line. When the failure lies outside this PR\'s diff (`main` fails it too, '
                        'or it comes from outside the repository, such as an advisory database) and no change inside the '
                        'PR clears it, push nothing and leave a draft whose body holds a paragraph starting `Parked:` '
                        'naming the failing check, its cause and the evidence: the PR waits for `main` to move, and this '
                        'run counts no attempt.'])


def exhaust(current, attempts, verdicts, cause):
    """A Builder PR out of fix runs: tell its work Issue what failed and strike it with the cause that found no run left,
    once per PR since its fix runs last started over, then close the PR unmerged and delete its branch. The closed PR keeps its diff at `refs/pull/<pr>/head`. A PR naming no Issue asks the user."""
    pr, branch = current['number'], current['headRefName']
    match = LINKED.search(current['body'] or '')
    if not match:
        flag(pr, f'{fix_attempts()} fix runs did not get this PR to merge, and its body names no Issue to record that on.')
        return
    issue = int(match[1])
    if orders.marked(issue, f'<!-- fix-exhausted #{pr} -->', restarted(pr)):
        call('pr', 'close', str(pr), '--delete-branch')
        return
    commits = orders.gh('pr', 'view', str(pr), '--json', 'commits')['commits']

    def reason(cause, before):
        if cause not in ('review', 'critic'):
            return f'{cause} failed'
        marked = verdicts if cause == 'review' else orders.marked(pr, 'CRITIC:')
        found = [c['body'] for c in marked if orders.created(c['created_at']) <= before][-1:] or ['']
        return f"{cause} rejected: {found[0].split(chr(10) * 2, 1)[-1].strip()}"

    lines, since, last = [], None, reason(cause, time.time())
    for attempt in attempts:
        ended_at = orders.created(attempt['created_at'])
        cause_ran = (re.search(r'answered `(\w+)`', attempt['body']) or [None, '?'])[1]
        if since is None:
            since = started(attempt['body']) or ended_at
        subjects = [c['messageHeadline'] for c in commits if since < orders.created(c['committedDate']) <= ended_at]
        lines.append(f"- `{cause_ran}` ({reason(cause_ran, ended_at)}): " + ('; '.join(subjects) or 'no commit'))
        since = ended_at
    comment(issue, f'<!-- fix-exhausted #{pr} -->\nPR #{pr} ({current["url"]}) used its {fix_attempts()} fix runs and was closed '
                   f'unmerged; its diff stays at that link, head `{current["headRefOid"]}`. Each line is a cause a fix '
                   f'run answered, its failing check or review finding, and the commits it pushed; the last is the cause '
                   f'that found no run left.\n\n'
                   + '\n'.join(lines) + f'\n- `{cause}` ({last}): no fix run left\n\nThe next build run continues from that head.')
    strike(issue, f'PR #{pr} used its {fix_attempts()} fix runs: {current["url"]}; last cause: '
                  + (last.splitlines() or [''])[0][:STRIKE_CAUSE_CAP])
    call('pr', 'close', str(pr), '--delete-branch')


def fixed(pr, cause, ran, run_url, verdict=None, plumbing=False, measured=''):
    """After a fix run that worked (`ran`): count the attempt on the PR (none for a `plumbing` run, L82, or one that left a
    `Parked:` paragraph on a PR parked under PARKS times), then park the PR or hand it on with its screen `verdict`. A ready
    head still holding the reject this run answered, with no `pre` or `check` running, gets its review run again (L24).
    The run's `measured` row goes to the PR's scorecard (L124)."""
    if not ran:
        print('the run made no tool call; it counts as no attempt')
        return
    current = link(view(pr))
    scorecard.add(pr, measured, 'fix', f"{cause}: {'draft' if current['isDraft'] else 'ready'}", run_url, summarise)
    held = parked(current)
    if not plumbing and not (held and len(orders.marked(pr, PARK, restarted(pr))) < PARKS):
        comment(pr, f'<!-- fix-attempt -->\nFix run {run_url} answered `{cause}`.')
    if held:
        park(current, '')
        return
    ended(current, verdict, run_url)
    if cause in ('review', 'critic') and not current['isDraft'] and not {'pre', 'check'} & orders.running(current):
        for run in review_runs(current, 'FAILURE', cause):
            call('run', 'rerun', run)


def carried(current, marker, context):
    """L24: whether `context` keeps an earlier approval for the PR's head. When the diff there has the patch-id of the
    diff at a head whose `marker` comment approved, set the same `success` status naming that head; a head GitHub can no
    longer diff, or cannot diff at all (HTTP 422 on #5484's 2.5 GB deletion), carries nothing, so the run is a full one."""
    if earlier := carry.approved_before(current, marker):
        status(current['headRefOid'], 'success', f'The diff is unchanged since {earlier[:9]}, which the {context} run approved', '', context)
    return bool(earlier)


def carried_over_tests(current, run_url):
    """L103: whether the PR's head changes only tests since the head the last `CRITIC:` comment names (`carry.over_tests`).
    Set the status that comment's verdict gave, naming that head, and run no model; a reject too, which `carry.open_reject`
    hands to a fix run."""
    if found := carry.over_tests(current):
        verdict, earlier = found
        status(current['headRefOid'], 'success' if verdict == 'approve' else 'failure',
               f'Only tests changed since {earlier[:9]}, which the critic run answered {verdict}', run_url, 'critic')
    return bool(found)


def review_task(pr, head):
    """The review run's task, or None when the PR is not open at `head` or is a draft: the body's `Scenarios:` and
    `Moves:` lines and never the rest of the body (rule 5), the work order (the title and body of the Issue the body
    names, which is the order and not the author's rationale), the full text of each scenario the `Scenarios:` line names
    as `main` holds it, then the earlier verdicts, whose findings the run re-derives."""
    current = view(pr)
    if current['state'] != 'OPEN' or current['headRefOid'] != head or current['isDraft']:
        return None
    if carried(current, 'VERDICT:', 'review'):
        return None
    named = re.findall(r'^(?:Scenarios|Moves):.*$', current['body'] or '', re.M)
    ids = ' '.join(line for line in named if line.startswith('Scenarios:'))
    linked = LINKED.search(current['body'] or '')
    order = orders.gh('issue', 'view', linked[1], '--json', 'title,body') if linked else None
    lines = [f'Review PR #{pr}, head {head}.', *named,
             *([f"\nThe work order:\n\n{order['title']}\n\n{order['body'] or ''}"] if order else []),
             '\nThe scenarios, as `main` holds them:\n\n' + (orders.clauses(ids, ROOT / 'scenarios') or 'The PR names none.')]
    earlier = [c['body'] for c in orders.marked(pr, 'VERDICT:')]
    if earlier:
        lines += ['\nEarlier verdicts, oldest first. Each finding is a claim to re-derive as Review run step 3 says, '
                  'never one to repeat:\n\n' + '\n\n---\n\n'.join(earlier)]
    return '\n'.join(lines)


def status(head, state, description, run_url, context='review'):
    call('api', f'repos/{{owner}}/{{repo}}/statuses/{head}', '-f', f'state={state}', '-f', f'context={context}',
         '-f', f'description={description}', '-f', f'target_url={run_url}')


FOLLOWUP = re.compile(r'^FOLLOWUP:[ \t]*(.*(?:\n(?!\s*$).*)*)', re.M)


def follow_up(pr, findings):
    """L24: file the approve's `FOLLOWUP:` block (its lines up to the next blank one) as one Issue, and return the
    findings with the block replaced by a `Follow-up:` line naming it."""
    block = FOLLOWUP.search(findings)
    if not block:
        return findings
    text = block[1].strip()
    title = f'Follow-up from PR #{pr}: ' + (text.splitlines() or [''])[0][:80]
    url = call('issue', 'create', '--title', title, '--body',
               f'{text}\n\nFound by the review of PR #{pr}, whose scenario does not name this case.').strip()
    return FOLLOWUP.sub(f'Follow-up: {url}', findings, 1)


def review_post(pr, head, reviewer, answer, ran, run_url, measured=''):
    """Publish a review run's answer on `head`: a VERDICT comment and the `review` status; a reject on a Builder PR
    starts a fix run. Lines that would forge a verdict field are dropped. A run whose model did no work (`ran` false)
    leaves `review` pending for pick to rerun. An approve's `FOLLOWUP:` block becomes an Issue. False when a run that worked holds no verdict. A verdict adds the run's `measured` row to the PR's scorecard (L124)."""
    current = view(pr)
    if current['state'] != 'OPEN' or current['headRefOid'] != head:
        print(f'PR #{pr} moved past {head}; the newer head gets its own review')
        return True
    answer = json.loads(answer) if answer.strip() else {}
    verdict = answer.get('verdict')
    if verdict not in ('approve', 'reject') and not ran:
        status(head, 'pending', 'The review run did no model work; the next build pick reruns it', run_url)
        return True
    if verdict not in ('approve', 'reject'):
        status(head, 'error', 'The review run gave no verdict', run_url)
        flag(pr, f'The review run {run_url} gave no verdict on {head}; rerun it from that page.')
        return False
    findings = '\n'.join(line for line in str(answer.get('findings', '')).splitlines()
                         if not re.match(r'(VERDICT|Head|Reviewed-by-Agent):', line))
    if verdict == 'approve':
        findings = follow_up(pr, findings)
    comment(pr, f'VERDICT: {verdict}\nHead: {head}\n\n{findings}\n\nReviewed-by-Agent: {reviewer}')
    scorecard.add(pr, measured, 'review', verdict, run_url, summarise)
    status(head, 'success' if verdict == 'approve' else 'failure', f'The review run answered {verdict}', run_url)
    if verdict == 'reject' and current['headRefName'].startswith('build/') and not current['isCrossRepository']:
        dispatch_fix(pr, head, 'review')
    return True


BAR = 'elegant, well designed and tasteful. That is the bar'
# L103: a reject posts as the critic wrote it, up to this many characters.
CRITIC_CAP = 6000
# L103: a finding line starting so is polish or an idea; it never blocks.
POLISH = re.compile(r'(NOTE:|ideas\b)')

def critic_task(pr, head, run_url=''):
    """The design critic's task (L103), or None when the PR is not open at `head` or is a draft. A PR that changes
    nothing under `apps/desktop/src/`, or only tests since the head the critic last judged, gets its `critic` status
    here, with no model run."""
    current = view(pr)
    if current['state'] != 'OPEN' or current['headRefOid'] != head or current['isDraft']:
        return None
    if not orders.touches_desktop(pr):
        status(head, 'success', 'The PR changes nothing under apps/desktop/src: no design critic run', '', 'critic')
        return None
    if carried_over_tests(current, run_url) or carried(current, 'CRITIC:', 'critic'):
        return None
    lines = [f'Critique PR #{pr}, head {head}, as `.agents/design-critic.md` says.',
             *re.findall(r'^(?:Scenarios|Moves):.*$', current['body'] or '', re.M),
             f'The user\'s bar for UI work, set in #400: "{BAR}". Judge the diff (`gh pr diff {pr}`, or `git diff '
             'origin/main...HEAD` when GitHub refuses a diff over 300 files) against it and `docs/design-system.md`, '
             '`docs/wireframes.md` and `GLOSSARY.md`. Capture `origin/main` and this head on the seeds and at the '
             'viewports of `.agents/data/harness.md`. Nothing the author wrote counts as intent (rule 5).']
    earlier = [c['body'] for c in orders.marked(pr, 'CRITIC:')]
    if earlier:
        last = orders.field(earlier[-1], 'Head', '')
        lines += ['\nThis is a later round (`.agents/design-critic.md`, Later rounds): judge the earlier findings below and '
                  + (f'`git diff {last}...HEAD`' if last else 'the commits since the last judged head') + ' only. Block '
                  'only on a block: an unfixed earlier block, a new block, a failure of the scenario\'s goal, or ugly or '
                  'hacky UI or code; raise no new polish and never block on an earlier `NOTE:`.',
                  '\nEarlier critic findings, oldest first:\n\n' + '\n\n---\n\n'.join(earlier)]
    return '\n'.join(lines)


def critic_post(pr, head, critic, answer, ran, run_url, measured=''):
    """Publish a design critic's answer on `head` (L103): a `CRITIC:` comment and the `critic` status; a reject on a
    Builder PR starts a fix run with cause `critic`. A run whose model did no work (`ran` false) leaves `critic` pending
    for pick to rerun. A reject posts its findings text as written, capped at CRITIC_CAP characters, and starts the fix run
    even when no line has the shape the prompt asks for. False when a run that worked holds no verdict, or a reject with
    no text. A verdict adds the run's `measured` row to the PR's scorecard (L124)."""
    current = view(pr)
    if current['state'] != 'OPEN' or current['headRefOid'] != head:
        print(f'PR #{pr} moved past {head}; the newer head gets its own critic run')
        return True
    answer = json.loads(answer) if answer.strip() else {}
    verdict = answer.get('verdict')
    findings = [re.sub(r'^\s*[-*+]\s+', '', line) for line in str(answer.get('findings', '')).splitlines()]
    findings = [line for line in findings if not re.match(r'(CRITIC|Head|Reviewed-by-Agent):', line)]
    if verdict not in ('approve', 'reject') and not ran:
        status(head, 'pending', 'The critic run did no model work; the next build pick reruns it', run_url, 'critic')
        return True
    if verdict not in ('approve', 'reject') or (verdict == 'reject' and not any(line.strip() for line in findings)):
        status(head, 'error', 'The critic run gave no usable verdict', run_url, 'critic')
        flag(pr, f'The critic run {run_url} gave no usable verdict on {head}; rerun it from that page.')
        return False
    if verdict == 'reject' and all(POLISH.match(line) for line in findings if line.strip()):
        verdict = 'approve'  # polish alone never blocks, in any round
    text = '\n'.join(findings)
    if len(text) > CRITIC_CAP:
        text = text[:CRITIC_CAP].rstrip() + '\n[cut: the critic wrote more than ' + str(CRITIC_CAP) + ' characters]'
    comment(pr, f'CRITIC: {verdict}\nHead: {head}\n\n' + text + f'\n\nReviewed-by-Agent: {critic}')
    scorecard.add(pr, measured, 'critic', verdict, run_url, summarise)
    status(head, 'success' if verdict == 'approve' else 'failure', f'The critic run answered {verdict}', run_url, 'critic')
    if verdict == 'reject' and current['headRefName'].startswith('build/') and not current['isCrossRepository']:
        dispatch_fix(pr, head, 'critic')
    return True


def task_or_nothing(task):
    """Print a task and exit 0, or exit 3 when there is none: the run has nothing to do."""
    print(task or '', end='')
    return 0 if task else 3


def main(args):
    run_url = (f"{os.environ.get('GITHUB_SERVER_URL', '')}/{os.environ.get('GITHUB_REPOSITORY', '')}"
               f"/actions/runs/{os.environ.get('GITHUB_RUN_ID', '')}")
    match args:
        case ['prompt', *name] if len(name) < 2:
            prompt(sys.stdin.read(), os.environ['GITHUB_OUTPUT'], *name)
        case ['worked', path]:
            return 0 if worked(path) else 1
        case ['measure', events, prompt_file]:
            scorecard.leave(events, prompt_file, CODEX_MODEL, os.environ['GITHUB_OUTPUT'], summarise)
        case ['engine', *schema] if len(schema) < 2:
            return engine(sys.stdin.read(), schema[0] if schema else None, os.environ['GITHUB_OUTPUT'])
        case ['engine-conflict']:
            return engine(sys.stdin.read(), None, os.environ['GITHUB_OUTPUT'], effort=CODEX_CONFLICT_EFFORT)
        case ['engine-read-only', schema]:
            return engine(sys.stdin.read(), schema, os.environ['GITHUB_OUTPUT'], rights=None, effort=CODEX_READ_ONLY_EFFORT)
        case ['claude-read-only', who, schema] if who in READ_ONLY:
            model, turns, budget, effort = READ_ONLY[who]
            return claude(sys.stdin.read(), model, schema, os.environ['GITHUB_OUTPUT'], rights=None, budget=budget, effort=effort,
                          flags=('--max-turns', str(turns), '--allowedTools', READ_ONLY_TOOLS))
        case ['pick']:
            orders.after_rate_limit(lambda: pick(slot_count()))
        case ['attach', branch]:
            attach(branch)
        case ['keep', branch, *issue] if len(issue) < 2 and all(number.isdigit() for number in issue):
            keep(branch, int(issue[0]) if issue else None, run_url)
        case ['screen', branch]:
            if ask := question(sys.stdin.read(), branch):
                print(encode(screen(ask)))
        case ['built', issue, slug, ran, verdict, *measured] if issue.isdigit() and ran in ('true', 'false') and len(measured) < 2:
            built(int(issue), slug, ran == 'true', sys.stdin.read(), run_url, decode(verdict), *measured)
        case ['unpark', pr] if pr.isdigit():
            unpark(int(pr))
        case ['fix-task', pr, head, cause] if pr.isdigit() and cause in CAUSES:
            if codex_slots(slot_count(), fixing(int(os.environ['GITHUB_RUN_ID'])))[1] < 1:
                print('Skip fix: build jobs and other fix runs hold every Codex slot (L23); a later pick starts the '
                      'repair this PR still needs.', file=sys.stderr)
                return 3
            return task_or_nothing(fix_task(int(pr), head, cause, int(os.environ['GITHUB_RUN_ID']), os.environ['GITHUB_OUTPUT']))
        case ['fixed', pr, cause, ran, verdict, plumbing, *measured] if pr.isdigit() and ran in ('true', 'false') and \
                plumbing in ('true', 'false') and len(measured) < 2:
            fixed(int(pr), cause, ran == 'true', run_url, decode(verdict), plumbing == 'true', *measured)
        case ['review-task', pr, head] if pr.isdigit():
            return task_or_nothing(review_task(int(pr), head))
        case ['review-post', pr, head, reviewer, ran, *measured] if pr.isdigit() and ran in ('true', 'false') and len(measured) < 2:
            return 0 if review_post(int(pr), head, reviewer, sys.stdin.read(), ran == 'true', run_url, *measured) else 1
        case ['critic-task', pr, head] if pr.isdigit():
            return task_or_nothing(critic_task(int(pr), head, run_url))
        case ['critic-post', pr, head, critic, ran, *measured] if pr.isdigit() and ran in ('true', 'false') and len(measured) < 2:
            return 0 if critic_post(int(pr), head, critic, sys.stdin.read(), ran == 'true', run_url, *measured) else 1
        case _:
            print('usage: builder.py prompt [<role>] | worked <file> | measure <events> <prompt file> | engine [<schema>] | engine-conflict | engine-read-only <schema> | claude-read-only <review|critic> <schema> | keep <branch> [<issue>] | attach <branch> | unpark <pr> | pick | screen <branch> | '
                  'built <issue> <slug> <ran> '
                  '<verdict> [<row>] | fix-task <pr> <head> <cause> | fixed <pr> <cause> <ran> <verdict> <plumbing> [<row>] | review-task <pr> <head> | '
                  'review-post <pr> <head> <reviewer> <ran> [<row>] | critic-task <pr> <head> | critic-post <pr> <head> <critic> <ran> [<row>]',
                  file=sys.stderr)
            return 2
    return 0


if __name__ == '__main__':
    try:
        sys.exit(main(sys.argv[1:]))
    except (OSError, ValueError, KeyError, TypeError, subprocess.SubprocessError) as error:
        print(f'builder: {error}', file=sys.stderr)
        sys.exit(4)
