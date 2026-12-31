#!/usr/bin/env python3
"""L23, L24: the model run a Builder job starts, and what it left: Claude Code, Codex or opencode, the token and
account its commits use, the slots it runs in, and the step outputs the rest of the loop reads. Exit 4: GitHub could
not be read or written.

With `CLAUDE_API` set, every Claude Code call runs on API credit with `ANTHROPIC_API_KEY`, and its value is the count of
build and fix slots (`slot_count`); `--max-budget-usd` caps a call: `BUILD_BUDGET` for a build or fix, `READ_ONLY` for a
review or critic. A build or fix starts on Codex with the user's ChatGPT login and falls back to Claude Code with the Max
token when Codex did no work; neither App lends a workflow a token, so a run's commits name its engine's account and push
with a Claude App token. A conflict fix resolves only the files git marked and runs their tests at a lower effort.
opencode's read-only runs allow reading, searching, skills and shell, deny edit and webfetch, and set aside a checkout's
own agent rules (`CHECKOUT_CONFIG`).
"""
import hashlib
import json
import os
import secrets
import shlex
import shutil
import signal
import subprocess
import sys
import time
import urllib.request
from contextlib import contextmanager
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
import deadline  # noqa: E402
import event_line  # noqa: E402
import image_tools  # noqa: E402
import scorecard  # noqa: E402

READER = Path(__file__).resolve().parent / 'bin'
HAIKU, HAIKU_BUDGET, HAIKU_EFFORT = 'claude-haiku-5-5', 0.25, 'low'
BUILD_BUDGET = 3
READ_ONLY = {
    'review': ('claude-sonnet-5-5', 60, 1.5, 'medium'),
    'critic': ('claude-sonnet-5-5', 60, 3, 'high'),
    'triage': ('claude-sonnet-5-5', 30, 0.75, 'medium'),
}
BUILD_EFFORT = 'medium'
CODEX_BUILD_EFFORT = BUILD_EFFORT
CODEX_CONFLICT_EFFORT = 'low'
CODEX_READ_ONLY_EFFORT = 'high'
READ_ONLY_TOOLS = 'Bash,Read,Glob,Grep,Skill'
READ_ONLY_PERMISSIONS = [
    {'action': 'read', 'resource': '*', 'effect': 'allow'},
    {'action': 'glob', 'resource': '*', 'effect': 'allow'},
    {'action': 'grep', 'resource': '*', 'effect': 'allow'},
    {'action': 'skill', 'resource': '*', 'effect': 'allow'},
    {'action': 'shell', 'resource': '*', 'effect': 'allow'},
    {'action': 'edit', 'resource': '*', 'effect': 'deny'},
    {'action': 'webfetch', 'resource': '*', 'effect': 'deny'},
]
READ_ONLY_OPENCODE = {'review': 'OPENCODE_REVIEW_MODEL', 'critic': 'OPENCODE_CRITIC_MODEL'}
CHECKOUT_CONFIG = ('opencode.json', 'opencode.jsonc', '.opencode')
EXCHANGE = 'https://api.anthropic.com/api/github/github-app-token-exchange'
AUDIENCE = 'claude-code-github-action'
RIGHTS = {'contents': 'write', 'pull_requests': 'write', 'issues': 'write', 'workflows': 'write'}
RUN_RIGHTS = {**RIGHTS, 'actions': 'read', 'checks': 'read'}
CLAUDE_MODEL = 'claude-sonnet-5-5'
CODEX_MODEL = 'gpt-6.1-sol'
CLAUDE_ACCOUNT = ('claude[bot]', '209825114+claude[bot]@users.noreply.github.com')
CODEX_ACCOUNT = ('chatgpt-codex-connector[bot]', '199175422+chatgpt-codex-connector[bot]@users.noreply.github.com')
OPENCODE_ACCOUNT = ('opencode[bot]', 'opencode[bot]@users.noreply.github.com')
CODEX_TOOLS = {'command_execution', 'file_change', 'mcp_tool_call', 'web_search'}

def tool_use(event):
    """Whether one event of a run is its model using a tool: an assistant message holding a `tool_use` part
    (claude-code-action's execution file, Claude Code's `stream-json`), a completed Codex item of `CODEX_TOOLS`, or an
    opencode `tool_use` event."""
    if event.get('type') == 'assistant':
        return any(part.get('type') == 'tool_use' for part in event.get('message', {}).get('content', []))
    if event.get('type') == 'tool_use':
        return True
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


@contextmanager
def as_app_token(revoke, rights=RIGHTS):
    """Run with GH_TOKEN set to a fresh Claude App token, revoking via `revoke` and restoring GH_TOKEN on exit."""
    previous = os.environ.get('GH_TOKEN')
    token = os.environ['GH_TOKEN'] = app_token(rights)
    try:
        yield token
    finally:
        try:
            revoke('api', '-X', 'DELETE', '/installation/token')
        finally:
            if previous is None:
                os.environ.pop('GH_TOKEN', None)
            else:
                os.environ['GH_TOKEN'] = previous


def stream(command, prompt, events, env, account, rights=RUN_RIGHTS):
    """Run `command` on `prompt` as `account`, `git` and `gh` holding a fresh App token with `rights` (a run's, unless
    None: then they keep the job's own `GH_TOKEN`), writing its stdout lines to `events`, which the public step log shows
    only as each event's kinds and `event_line.label`s; revokes the App token after. Returns the exit code, 0 for a run
    `deadline.ends` cut off."""
    if rights is not None:
        name, email = account
        env = {**env, 'GH_TOKEN': app_token(rights), 'GIT_AUTHOR_NAME': name, 'GIT_AUTHOR_EMAIL': email,
               'GIT_COMMITTER_NAME': name, 'GIT_COMMITTER_EMAIL': email}
    env = {**env, 'PATH': f"{READER}{os.pathsep}{env.get('PATH', os.defpath)}"}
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
                if event.get('type') == 'error':
                    why = message if isinstance(message, str) else (event.get('error') or {}).get('message')
                    if isinstance(why, str):
                        print(f'::error::{why}', flush=True)
    finally:
        if rights is not None:
            subprocess.run(['gh', 'api', '-X', 'DELETE', '/installation/token'], env=env, timeout=60)
    cut = run.returncode == -signal.SIGKILL and time.monotonic() >= deadline.ends
    return 0 if cut else run.returncode


def answer_out(output, answer):
    """Append the step output `structured_output`, `answer`."""
    delimiter = 'ANSWER_' + secrets.token_hex(8)
    with open(output, 'a') as out:
        out.write(f'structured_output<<{delimiter}\n{answer}\n{delimiter}\n')


def switched():
    """Whether `CLAUDE_API` moves Claude Code onto API credit."""
    return bool(os.environ.get('CLAUDE_API'))


def api_flags(budget, effort):
    """The `claude` flags that set a call's `effort`, and on API credit cap it at `budget` dollars."""
    return ['--effort', effort, *(['--max-budget-usd', str(budget)] if switched() else [])]


def slot_count():
    """The build and fix slots: `CLAUDE_API` when set, which must be a positive integer, else `CODEX_RUNS` plus
    `CLAUDE_RUNS` and `OPENCODE_RUNS`."""
    given = os.environ.get('CLAUDE_API', '')
    if not given:
        return int(os.environ['CODEX_RUNS']) + int(os.environ.get('CLAUDE_RUNS') or 0) + opencode_runs()
    if not (given.isdigit() and int(given) > 0):
        raise SystemExit(f'::error::CLAUDE_API must be the positive number of build and fix slots, not {given!r}')
    return int(given)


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


def haiku(label, prompt, schema, flags=(), cwd=None):
    """The answer to `prompt` under the JSON Schema `schema` from one Haiku call of three turns with no tools, capped at `HAIKU_BUDGET`
    dollars on API credit, logged as `label`. Raises when the call fails."""
    out = subprocess.run(['claude', '-p', '--model', HAIKU, '--tools', '', '--max-turns', '3',
                          '--output-format', 'json', '--json-schema', json.dumps(schema), *flags, *api_flags(HAIKU_BUDGET, HAIKU_EFFORT)],
                         input=prompt, text=True, capture_output=True, timeout=300, check=True, env=claude_env(), cwd=cwd)
    result = json.loads(out.stdout)
    log_cost(label, result.get('total_cost_usd'))
    if result.get('is_error'):
        raise ValueError(f"the call ended in {result.get('subtype')}")
    return result.get('structured_output')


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


def clock_on():
    """L23: whether this run shows its Claude Code the time used against `deadline.ENGINE_SECONDS`. `CLAUDE_CLOCK` is `on`
    (every run), `off` (no run) or, unset or empty, `half`: the runs whose `GITHUB_RUN_ID` hashes to an even number, a hash
    since the run id also picks the engine of a slot (`pick`), so its parity could follow the engine."""
    mode = os.environ.get('CLAUDE_CLOCK') or 'half'
    if mode not in ('on', 'off', 'half'):
        raise SystemExit(f'::error::CLAUDE_CLOCK must be on, off or half, not {mode!r}')
    return mode == 'on' or (mode == 'half' and hashlib.sha256(os.environ.get('GITHUB_RUN_ID', '').encode()).digest()[0] % 2 == 0)


def clock_settings(home):
    """L23: the `--settings` JSON that adds the PostToolUse hook `elapsed.py`, and stamps `home/clock` with the epoch time the
    engine phase began (`deadline.ends` less `ENGINE_SECONDS`, so time spent on Codex first counts)."""
    (home / 'clock').write_text(str(time.time() - (deadline.ENGINE_SECONDS - (deadline.ends - time.monotonic()))))
    command = f"python3 {shlex.quote(str(Path(__file__).parent / 'elapsed.py'))} {deadline.ENGINE_SECONDS}"
    return json.dumps(dict(hooks=dict(PostToolUse=[dict(hooks=[dict(type='command', command=command)])])))


def claude(prompt, model, schema, output, rights=RUN_RIGHTS, budget=BUILD_BUDGET, effort=BUILD_EFFORT, flags=('--dangerously-skip-permissions',),
           clock=False):
    """L23: run `prompt` on Claude Code's `model` in this checkout, signed in with the Max token in
    `CLAUDE_CODE_OAUTH_TOKEN` or, with `CLAUDE_API` set, on API credit capped at `budget` dollars (`claude_env`), at `effort` on both, answering
    the JSON Schema `schema` unless it is None. With `clock`, a hook tells the model its elapsed time (`clock_settings`). `flags` are the permission flags; `rights` is as `stream` reads it.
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
    if clock:
        command += ['--settings', clock_settings(home)]
    code = stream(command, prompt, events, claude_env(), CLAUDE_ACCOUNT, rights)
    seen = list(map(json.loads, events.read_text().splitlines()))
    results = [event for event in seen if event.get('type') == 'result']
    if not any(map(tool_use, seen)):
        say_why(seen)
    log_cost(model, results[-1].get('total_cost_usd') if results else None)
    if schema is not None and results and isinstance(results[-1].get('structured_output'), dict):
        answer_out(output, json.dumps(results[-1]['structured_output']))
    return code


def claude_read_only(who, prompt, schema, output):
    """L24: run a review or design-critic prompt, `who`, on Claude Code's read-only model and tool set, holding no App
    token."""
    model, turns, budget, effort = READ_ONLY[who]
    return claude(prompt, model, schema, output, rights=None, budget=budget, effort=effort,
                  flags=('--max-turns', str(turns), '--allowedTools', READ_ONLY_TOOLS))


def codex_directory():
    """The Codex state directory: retained for a boxd job, temporary on other runners."""
    return state_directory('codex')


def state_directory(name):
    """The `name` state directory: retained for a boxd job, temporary on other runners."""
    return Path(os.environ.get('ROUNDUP_AGENT_MEMORY', os.environ['RUNNER_TEMP'])) / name


def codex_home(login, home):
    """Sign Codex in with the ChatGPT login `login` in the new directory `home`, outside the checkout so no commit takes
    it, and return `home`; raises ValueError when `login` is no ChatGPT login."""
    auth = json.loads(login or '{}')
    if auth.get('auth_mode') != 'chatgpt' or not auth.get('tokens'):
        raise ValueError('CODEX_AUTH holds no ChatGPT login: seed the CODEX_AUTH_JSON secret with `codex login`')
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


def opencode_model():
    """The opencode model a run starts, from `OPENCODE_MODEL`: '' when unset, and then opencode never starts."""
    return os.environ.get('OPENCODE_MODEL', '')


def opencode_runs():
    """The build and fix slots opencode runs in: `OPENCODE_RUNS`, and none unless `OPENCODE_MODEL` names a model."""
    return int(os.environ.get('OPENCODE_RUNS') or 0) if opencode_model() else 0


def opencode_directory():
    """The opencode state directory: retained for a boxd job, temporary on other runners."""
    return state_directory('opencode')


def answer_text(seen):
    """The text of the last `text` part among opencode's events `seen`: its answer."""
    texts = [event['part'].get('text', '') for event in seen
             if event.get('type') == 'text' and isinstance(event.get('part'), dict)]
    return texts[-1] if texts else ''


def matching(text, schema):
    """The JSON object `text` holds, when it parses and holds every key `schema` requires; None otherwise. A fence or
    words around it are dropped first."""
    body = text.strip()
    if body.startswith('```'):
        body = body.split('\n', 1)[1] if '\n' in body else ''
        body = body.rsplit('```', 1)[0].strip()
    for attempt in (body, body[body.find('{'):body.rfind('}') + 1] if '{' in body and '}' in body else ''):
        try:
            value = json.loads(attempt)
        except ValueError:
            continue
        required = json.loads(schema or '{}').get('required', [])
        if isinstance(value, dict) and all(key in value for key in required):
            return value
    return None


def log_opencode_usage(label, seen):
    """One line of the log and the job summary for an opencode call's token use, summed over its `step_finish` steps:
    input, cached input and output tokens, the cached share of the input, and the cost it reported."""
    steps = [event.get('part') or {} for event in seen if event.get('type') == 'step_finish']
    tokens = [step.get('tokens') or {} for step in steps]
    total = {key: sum(token.get(key) or 0 for token in tokens) for key in ('input', 'output')}
    cached = sum((token.get('cache') or {}).get('read') or 0 for token in tokens)
    share = f"{cached / total['input']:.0%}" if total['input'] else 'n/a'
    cost = sum(step.get('cost') or 0 for step in steps)
    log_line(f"usage of {label}: input {total['input']}, cached input {cached} ({share}), output {total['output']}, "
             f'cost ${cost:.4f}' if steps else f'usage of {label}: not reported')


def opencode_read_only_model(who):
    """The opencode model a read-only `who` run starts, from `OPENCODE_REVIEW_MODEL` or `OPENCODE_CRITIC_MODEL`: '' when
    unset, and then the run stays on Claude Code."""
    return os.environ.get(READ_ONLY_OPENCODE[who], '')


def set_aside_config(held):
    """Move the checkout's opencode config into `held` for a read-only run, so a PR's own rules cannot widen its
    permissions: project config loads before `OPENCODE_CONFIG_CONTENT`, but its agent rules append after them. Returns
    what moved, for `restore_config`."""
    held.mkdir(parents=True, exist_ok=True)
    moved = []
    for name in CHECKOUT_CONFIG:
        source = Path(name)
        if source.exists() or source.is_symlink():
            target = held / name
            source.rename(target)
            moved.append((source, target))
    return moved


def restore_config(moved):
    """Put back what `set_aside_config` moved, even after a failed run: anything the run left at the same path goes
    first."""
    for source, target in moved:
        if source.is_dir() and not source.is_symlink():
            shutil.rmtree(source)
        elif source.exists() or source.is_symlink():
            source.unlink()
        target.rename(source)


def opencode(prompt, model, schema, output, rights=RUN_RIGHTS, read_only=False):
    """L23: run `prompt` on the opencode CLI's `model` in this checkout, answering the JSON Schema `schema` unless it is
    None: opencode takes no schema, so it is asked for one JSON value and its answer is read as one. Appends the step
    output `execution_file`, its event lines, before the run starts, and `structured_output`, its answer, and writes the
    model beside them for `engine_model`. `rights` is as `stream` reads it. A `read_only` run gets
    `READ_ONLY_PERMISSIONS` inline and the checkout's config set aside while it runs. Logs its token use and cost. Returns
    opencode's exit code."""
    home = opencode_directory()
    home.mkdir(mode=0o700, exist_ok=True)
    events = home / 'events.jsonl'
    (home / 'model').write_text(model + '\n')
    with open(output, 'a') as out:
        out.write(f'execution_file={events}\n')
    if schema is not None:
        prompt = f'{prompt}\n\nAnswer with one JSON value only, matching this JSON Schema:\n{schema}'
    env = {**os.environ, **deadline.BASH_LIMITS}
    moved = []
    if read_only:
        env['OPENCODE_CONFIG_CONTENT'] = json.dumps({'permissions': READ_ONLY_PERMISSIONS})
        moved = set_aside_config(home / 'checkout-config')
    try:
        code = stream(['opencode', 'run', '--format', 'json', '--archived', '--auto', '--model', model], prompt, events,
                      env, OPENCODE_ACCOUNT, rights)
    finally:
        restore_config(moved)
    seen = scorecard.events(events.read_text())
    log_opencode_usage(model, seen)
    if schema is not None and (value := matching(answer_text(seen), schema)) is not None:
        answer_out(output, json.dumps(value))
    return code


def opencode_read_only(who, prompt, schema, output):
    """L24: run a review or design-critic prompt, `who`, on the opencode model its repository variable names, holding no
    App token and only `READ_ONLY_PERMISSIONS`."""
    model = opencode_read_only_model(who)
    if not model:
        raise SystemExit(f'::error::{READ_ONLY_OPENCODE[who]} is empty: the run has no opencode model')
    return opencode(prompt, model, schema, output, rights=None, read_only=True)


def engine_model(events):
    """The model that wrote the event lines at `events`: the one `opencode` writes beside them, else `CODEX_MODEL`, which
    Codex's lines name no model for."""
    side = Path(events).with_name('model') if events else None
    return side.read_text().strip() if side and side.is_file() else CODEX_MODEL


def engine_order():
    """The engines `engine` tries, in order: opencode first in its `OPENCODE_RUNS` slots, then Codex or Claude Code by
    their slots. `CLAUDE_API` keeps Claude Code alone; `CODEX_ONLY` drops Claude Code."""
    if switched():
        return ['Claude Code']
    opencode_share, share = opencode_runs(), int(os.environ.get('CLAUDE_RUNS') or 0)
    slot = int(os.environ['GITHUB_RUN_ID']) % slot_count() if opencode_share or share else 0
    order = ['Claude Code', 'Codex'] if share and opencode_share <= slot < opencode_share + share else ['Codex', 'Claude Code']
    if os.environ.get('CODEX_ONLY'):
        order = [name for name in order if name != 'Claude Code'] or ['Codex']
    if opencode_share and slot < opencode_share:
        order.insert(0, 'OpenCode')
    return order


def engine(prompt, schema, output, rights=RUN_RIGHTS, effort=CODEX_BUILD_EFFORT):
    """L23: run `prompt` on the first engine `engine_order` names and, when that model used no tool (a usage limit or a
    setup failure such as a broken ChatGPT login, as `worked` reads it, so the checkout is untouched), on the other. With
    `CLAUDE_API` set Codex never starts: Claude Code runs on API credit at once. The ChatGPT login leaves the environment
    first, so another engine's shell never holds it. With `CODEX_ONLY` set there is no Claude Code: a Codex run that did
    no work fails. An opencode engine runs here only with a run's token (`rights`); a read-only run starts it through
    `opencode_read_only`. `rights` is as `stream` reads it; `effort` is the reasoning effort of Codex and of Claude Code. Returns the exit code of
    the run that was last."""
    login = os.environ.pop('CODEX_AUTH', '')
    image_tools.sync_index()

    def codex_or_none():
        try:
            return codex(login, prompt, CODEX_MODEL, schema, output, rights, effort)
        except ValueError as error:
            print(f'::error::Codex did not start: {error}')
            return 1

    engines = {'OpenCode': (lambda: opencode(prompt, opencode_model(), schema, output, rights), opencode_directory() / 'events.jsonl'),
               'Claude Code': (lambda: claude(prompt, CLAUDE_MODEL, schema, output, rights=rights, effort=effort, clock=clock_on()), Path(os.environ['RUNNER_TEMP']) / 'claude' / 'events.jsonl'),
               'Codex': (codex_or_none, codex_directory() / 'events.jsonl')}
    order = [name for name in engine_order() if rights is not None or name != 'OpenCode']
    code = engines[order[0]][0]()
    if worked(engines[order[0]][1]):
        return code
    if len(order) == 1:
        if switched():
            return code
        if os.environ.get('CODEX_ONLY'):
            print('::error::Codex did no work and CODEX_ONLY forbids Claude Code', file=sys.stderr)
        return code or 1
    print(f'engine: {order[0]} did no work; falling back to {order[1]}', file=sys.stderr)
    return engines[order[1]][0]()


