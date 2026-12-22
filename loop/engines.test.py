#!/usr/bin/env python3
import io
import json
import os
import sys
import tempfile
import time
import unittest
from contextlib import redirect_stderr, redirect_stdout
from pathlib import Path
from unittest.mock import patch

import engines


def execution(*parts):
    file = tempfile.NamedTemporaryFile('w', suffix='.json', delete=False)
    json.dump([dict(type='system'), *[dict(type='assistant', message=dict(content=[dict(type=t)])) for t in parts]], file)
    file.close()
    return file.name


def codex_events(*items, end='turn.completed'):
    """Codex's `--json` event lines for a turn whose completed items have the types `items`."""
    file = tempfile.NamedTemporaryFile('w', suffix='.jsonl', delete=False)
    for event in (dict(type='thread.started', thread_id='t'), dict(type='turn.started'),
                  *[dict(type='item.completed', item=dict(id=f'item_{n}', type=t)) for n, t in enumerate(items)],
                  dict(type=end)):
        file.write(json.dumps(event) + '\n')
    file.close()
    return file.name


WORKED = execution('text', 'tool_use')
IDLE_RUN = execution('text')
CODEX_WORKED = codex_events('agent_message', 'command_execution', 'agent_message')
CODEX_REFUSED = codex_events('error', end='turn.failed')


class Worked(unittest.TestCase):
    def test_l23_a_run_works_only_when_its_model_used_a_tool(self):
        self.assertTrue(engines.worked(WORKED))
        self.assertFalse(engines.worked(IDLE_RUN))
        self.assertFalse(engines.worked(''))
        self.assertFalse(engines.worked('/nonexistent/execution.json'))

    def test_l23_a_codex_run_works_only_when_its_model_used_a_tool(self):
        for kind in ('command_execution', 'file_change', 'mcp_tool_call', 'web_search'):
            self.assertTrue(engines.worked(codex_events('agent_message', kind)), kind)
        self.assertTrue(engines.worked(CODEX_WORKED))
        self.assertFalse(engines.worked(CODEX_REFUSED))
        self.assertFalse(engines.worked(codex_events('reasoning', 'agent_message')))

    def test_l23_an_opencode_run_works_only_when_its_model_used_a_tool(self):
        self.assertTrue(engines.worked(execution('step_start', 'tool_use', 'text')))
        self.assertFalse(engines.worked(execution('step_start', 'text', 'step_finish')))


FAKE_CODEX = '''#!/usr/bin/env python3
import json, os, sys
args = sys.argv[1:]
answer = args[args.index('--output-last-message') + 1]
json.dump(dict(args=args, prompt=sys.stdin.read(), env={k: os.environ.get(k) for k in (
    'CODEX_HOME', 'GH_TOKEN', 'CODEX_AUTH', 'GIT_AUTHOR_NAME', 'GIT_COMMITTER_EMAIL')}), open(os.environ['SEEN'], 'w'))
if os.environ.get('CODEX_MODE') == 'limit':
    print(json.dumps(dict(type='turn.failed', error=dict(message='usage limit reached'))))
    sys.exit(1)
print(json.dumps(dict(type='item.completed', item=dict(type='command_execution', aggregated_output='TOKEN=hidden'))))
print(json.dumps(dict(type='turn.completed', usage=dict(input_tokens=1000, cached_input_tokens=750, output_tokens=40))))
print('not json')
open(answer, 'w').write('{"ask":""}')
sys.exit(int(os.environ.get('EXIT', '0')))
'''


FAKE_OPENCODE = '''#!/usr/bin/env python3
import json, os, sys
json.dump(dict(args=sys.argv[1:], prompt=sys.stdin.read(), env={k: os.environ.get(k) for k in (
    'GH_TOKEN', 'GIT_AUTHOR_NAME', 'GIT_COMMITTER_EMAIL', 'OPENCODE_CONFIG_CONTENT')},
    checkout=[os.path.exists(name) for name in ('opencode.json', 'opencode.jsonc', '.opencode')]),
    open(os.environ['SEEN_OPENCODE'], 'w'))
if os.environ.get('OPENCODE_MODE') == 'limit':
    print(json.dumps(dict(type='text', part=dict(type='text', text='usage limit reached'))))
    sys.exit(1)
print(json.dumps(dict(type='step_start', part=dict(type='step-start'))))
print(json.dumps(dict(type='tool_use', part=dict(type='tool', tool='shell'))))
print(json.dumps(dict(type='text', part=dict(type='text', text='{"ask": "from opencode"}'))))
print(json.dumps(dict(type='step_finish', part=dict(type='step-finish', cost=0, tokens=dict(input=1000, output=40, cache=dict(read=750))))))
sys.exit(int(os.environ.get('EXIT', '0')))
'''


def engines_clock(run_id, mode=''):
    with patch.dict(os.environ, CLAUDE_CLOCK=mode, GITHUB_RUN_ID=run_id):
        return engines.clock_on()


class Codex(unittest.TestCase):
    LOGIN = json.dumps(dict(auth_mode='chatgpt', tokens=dict(access_token='access', refresh_token='refresh')))

    def run_codex(self, path, schema, login=LOGIN, code=0):
        """`engines.codex` with fake `codex` and `gh` on PATH: what `codex` saw, the step outputs, the log, the
        `gh` calls, the rights asked of the App and the exit code."""
        bin = Path(path, 'bin')
        bin.mkdir()
        (bin / 'codex').write_text(FAKE_CODEX)
        (bin / 'gh').write_text(f'#!/usr/bin/env bash\necho "gh $*" >>"{path}/calls"\n')
        for tool in bin.iterdir():
            tool.chmod(0o755)
        Path(path, 'temp').mkdir()
        output, out = Path(path, 'output'), io.StringIO()
        with patch.dict(os.environ, RUNNER_TEMP=f'{path}/temp', SEEN=f'{path}/seen', EXIT=str(code),
                        PATH=f"{bin}:{os.environ['PATH']}"), \
                patch.object(engines, 'app_token', return_value='fresh') as token, redirect_stdout(out), redirect_stderr(out):
            exit_code = engines.codex(login, 'Build U1.', 'gpt-6.1-sol', schema, output)
        seen = json.loads(Path(path, 'seen').read_text())
        return seen, output.read_text(), out.getvalue(), Path(path, 'calls').read_text(), token.call_args, exit_code

    def test_l23_codex_runs_the_prompt_signed_in_outside_the_checkout_with_a_runs_token(self):
        schema = '{"type":"object","properties":{"ask":{"type":"string"}},"required":["ask"],"additionalProperties":false}'
        with tempfile.TemporaryDirectory() as path:
            seen, output, log, calls, rights, code = self.run_codex(path, schema)
            home = f'{path}/temp/codex'
            self.assertEqual(json.loads(Path(home, 'auth.json').read_text()), json.loads(self.LOGIN))
            self.assertEqual(Path(home, 'schema.json').read_text(), schema)
            self.assertIn('TOKEN=hidden', Path(home, 'events.jsonl').read_text())
        self.assertEqual(seen['prompt'], 'Build U1.')
        self.assertEqual(seen['args'][:6], ['exec', '--json', '--model', 'gpt-6.1-sol', '--sandbox', 'danger-full-access'])
        self.assertEqual(seen['args'][6:8], ['-c', 'model_reasoning_effort="medium"'])
        self.assertEqual(seen['args'][-3:], ['--output-schema', f'{home}/schema.json', '-'])
        self.assertEqual(seen['env'], dict(CODEX_HOME=home, GH_TOKEN='fresh', CODEX_AUTH=None,
                                           GIT_AUTHOR_NAME='chatgpt-codex-connector[bot]',
                                           GIT_COMMITTER_EMAIL='199175422+chatgpt-codex-connector[bot]@users.noreply.github.com'))
        self.assertEqual(rights.args, (dict(contents='write', pull_requests='write', issues='write', workflows='write',
                                            actions='read', checks='read'),))
        self.assertEqual(calls, 'gh auth setup-git --hostname github.com\ngh api -X DELETE /installation/token\n')
        self.assertTrue(log.startswith('::add-mask::access\n::add-mask::refresh\n'))
        self.assertIn('\nitem.completed command_execution\n', log)
        self.assertIn('usage of gpt-6.1-sol: input 1000, cached input 750 (75%), output 40\n', log)
        self.assertNotIn('hidden', log)
        self.assertNotIn('not json', log)
        execution, answer = output.split('\n', 1)
        self.assertEqual(execution, f'execution_file={home}/events.jsonl')
        self.assertRegex(answer, r'^structured_output<<(ANSWER_\w+)\n\{"ask":""\}\n\1\n$')
        self.assertEqual(code, 0)

    def test_l23_a_codex_run_with_no_schema_answers_nothing_and_its_exit_code_is_the_steps(self):
        with tempfile.TemporaryDirectory() as path:
            seen, output, _, calls, _, code = self.run_codex(path, None, code=1)
            self.assertTrue(engines.worked(output.removeprefix('execution_file=').strip()))
        self.assertNotIn('--output-schema', seen['args'])
        self.assertNotIn('structured_output', output)
        self.assertIn('gh api -X DELETE /installation/token', calls)
        self.assertEqual(code, 1)

    def test_l23_codex_refuses_to_start_without_a_chatgpt_login(self):
        for login in ('', json.dumps(dict(auth_mode='apikey', tokens=dict(access_token='a'))),
                      json.dumps(dict(auth_mode='chatgpt'))):
            with self.subTest(login=login), tempfile.TemporaryDirectory() as path, \
                    patch.dict(os.environ, RUNNER_TEMP=path), self.assertRaisesRegex(ValueError, 'CODEX_AUTH_JSON'):
                engines.codex(login, 'Build U1.', 'gpt-6.1-sol', None, f'{path}/output')


class Stream(unittest.TestCase):
    def test_l23_a_codex_error_event_with_a_text_message_is_logged_not_a_crash(self):
        lines = [dict(type='error', message='schema rejected'), 'text', dict(type='x', message='s', item='s'), dict(type='assistant', message=dict(content=['x'] + [dict(type='tool_use', name='Bash', input=dict(command=c)) for c in ('cd apps/desktop && FOO=1 pnpm vitest related src/a.ts', 'FOO=1 gh api -H "x"', 'echo ghp_abc')]))]
        out = io.StringIO()
        with tempfile.TemporaryDirectory() as path, redirect_stdout(out):
            code = engines.stream([sys.executable, '-c', 'import json,sys; [print(json.dumps(l)) for l in %r]' % lines], '', f'{path}/events', {}, None, None)
        self.assertEqual(code, 0)
        self.assertIn('::error::schema rejected', out.getvalue())
        self.assertIn('assistant  tool_use pnpm vitest related tool_use gh api tool_use echo\n', out.getvalue())

    def test_l23_codex_gets_a_closed_schema_with_every_property_required(self):
        schema = {'type': 'object', 'properties': {'verdict': {'enum': ['approve', 'reject']}, 'findings': {'type': 'string'}},
                  'required': ['verdict']}
        self.assertEqual(engines.strict(schema), {
            'type': 'object', 'properties': {'verdict': {'type': 'string', 'enum': ['approve', 'reject']},
                                             'findings': {'type': 'string'}},
            'required': ['verdict', 'findings'], 'additionalProperties': False})

    def test_l23_a_run_the_deadline_cuts_off_ends_the_step_green_and_a_silent_one_does_not(self):
        hang = [sys.executable, '-c', 'import time; print("{}", flush=True); time.sleep(60)']
        for ends, idle, want in ((0.5, 30, 0), (30, 0.5, -9)):
            with self.subTest(want=want), tempfile.TemporaryDirectory() as path, redirect_stdout(io.StringIO()), \
                    patch.object(engines.deadline, 'ends', time.monotonic() + ends), \
                    patch.object(engines.deadline.lines, '__defaults__', (None, idle)):
                self.assertEqual(engines.stream(hang, '', f'{path}/events', dict(os.environ), None, None), want)


FAKE_CLAUDE = '''#!/usr/bin/env python3
import json, os, sys
json.dump(dict(args=sys.argv[1:], prompt=sys.stdin.read(), env={k: os.environ.get(k) for k in (
    'CLAUDE_CODE_OAUTH_TOKEN', 'CODEX_AUTH', 'GH_TOKEN', 'GIT_AUTHOR_NAME', 'ANTHROPIC_API_KEY')}), open(os.environ['SEEN_CLAUDE'], 'w'))
if os.environ['CLAUDE_MODE'] == 'works':
    print(json.dumps(dict(type='assistant', message=dict(content=[dict(type='tool_use')]))))
    print(json.dumps(dict(type='result', is_error=False, structured_output=dict(ask='from claude'))))
else:
    print(json.dumps(dict(type='result', is_error=True, result='Claude usage limit reached')))
    sys.exit(1)
'''


class Opencode(unittest.TestCase):
    def run_opencode(self, path, schema, code=0, rights=engines.RUN_RIGHTS, read_only=False, who='review', model='opencode/free'):
        """`engines.opencode` or `engines.opencode_read_only` with fake `opencode` and `gh` on PATH: what `opencode`
        saw, the step outputs, the log, the `gh` calls, the rights asked of the App and the exit code."""
        bin = Path(path, 'bin')
        bin.mkdir()
        (bin / 'opencode').write_text(FAKE_OPENCODE)
        (bin / 'gh').write_text(f'#!/usr/bin/env bash\necho "gh $*" >>"{path}/calls"\n')
        for tool in bin.iterdir():
            tool.chmod(0o755)
        Path(path, 'temp').mkdir()
        output, out = Path(path, 'output'), io.StringIO()
        variables = {'OPENCODE_REVIEW_MODEL': '', 'OPENCODE_CRITIC_MODEL': ''}
        if read_only:
            variables[engines.READ_ONLY_OPENCODE[who]] = model
        with patch.dict(os.environ, {**variables, **dict(RUNNER_TEMP=f'{path}/temp', SEEN_OPENCODE=f'{path}/seen', OPENCODE_MODE='works',
                                                        EXIT=str(code), PATH=f"{bin}:{os.environ['PATH']}")}), \
                patch.object(engines, 'app_token', return_value='fresh') as token, redirect_stdout(out), redirect_stderr(out):
            os.environ.pop('OPENCODE_CONFIG_CONTENT', None)
            exit_code = (engines.opencode_read_only(who, 'Build U1.', schema, output) if read_only
                         else engines.opencode('Build U1.', model, schema, output, rights))
        seen = json.loads(Path(path, 'seen').read_text())
        calls = Path(path, 'calls').read_text() if Path(path, 'calls').exists() else ''
        return seen, output.read_text(), out.getvalue(), calls, token.call_args, exit_code

    def test_l23_opencode_runs_the_prompt_with_a_runs_token_and_reads_its_answer(self):
        schema = '{"type":"object","properties":{"ask":{"type":"string"}},"required":["ask"],"additionalProperties":false}'
        with tempfile.TemporaryDirectory() as path:
            seen, output, log, calls, rights, code = self.run_opencode(path, schema)
            home = f'{path}/temp/opencode'
            self.assertEqual(Path(home, 'model').read_text(), 'opencode/free\n')
            self.assertEqual(engines.engine_model(f'{home}/events.jsonl'), 'opencode/free')
            self.assertIn('"type": "tool_use"', Path(home, 'events.jsonl').read_text())
        self.assertEqual(seen['prompt'].splitlines()[0], 'Build U1.')
        self.assertIn(schema, seen['prompt'])
        self.assertEqual(seen['args'], ['run', '--format', 'json', '--archived', '--auto', '--model', 'opencode/free'])
        self.assertEqual(seen['env'], dict(GH_TOKEN='fresh', GIT_AUTHOR_NAME='opencode[bot]',
                                           GIT_COMMITTER_EMAIL='opencode[bot]@users.noreply.github.com',
                                           OPENCODE_CONFIG_CONTENT=None))
        self.assertEqual(rights.args, (engines.RUN_RIGHTS,))
        self.assertEqual(calls, 'gh auth setup-git --hostname github.com\ngh api -X DELETE /installation/token\n')
        self.assertIn('usage of opencode/free: input 1000, cached input 750 (75%), output 40, cost $0.0000\n', log)
        execution, answer = output.split('\n', 1)
        self.assertEqual(execution, f'execution_file={home}/events.jsonl')
        self.assertRegex(answer, r'^structured_output<<(ANSWER_\w+)\n\{"ask": "from opencode"\}\n\1\n$')
        self.assertEqual(code, 0)

    def test_l23_an_opencode_answer_that_is_no_json_leaves_no_structured_output(self):
        with tempfile.TemporaryDirectory() as path, patch.object(engines, 'answer_text', return_value='no json here'):
            seen, output, log, calls, rights, code = self.run_opencode(path, '{"type":"object","required":["ask"]}')
        self.assertNotIn('structured_output', output)
        self.assertIn('execution_file=', output)
        self.assertEqual(code, 0)

    def test_l24_an_opencode_read_only_run_gets_its_model_and_controlled_config_and_no_app_token(self):
        schema = '{"type":"object","properties":{"ask":{"type":"string"}},"required":["ask"],"additionalProperties":false}'
        with tempfile.TemporaryDirectory() as path, patch.dict(os.environ, GH_TOKEN='read'):
            seen, output, log, calls, rights, code = self.run_opencode(path, schema, rights=None, read_only=True,
                                                                       model='google-ai-plan/gemini-4-hydrogen')
        self.assertEqual(seen['args'], ['run', '--format', 'json', '--archived', '--auto', '--model',
                                        'google-ai-plan/gemini-4-hydrogen'])
        self.assertEqual(json.loads(seen['env']['OPENCODE_CONFIG_CONTENT']),
                         {'permissions': engines.READ_ONLY_PERMISSIONS})
        self.assertEqual((seen['env']['GH_TOKEN'], seen['env']['GIT_AUTHOR_NAME']), ('read', None))
        self.assertIsNone(rights)
        self.assertEqual(calls, '')
        self.assertIn('{"ask": "from opencode"}', output)
        self.assertEqual(code, 0)

    def test_l24_a_critic_read_only_run_reads_its_own_model_variable(self):
        with tempfile.TemporaryDirectory() as path:
            seen, output, log, calls, rights, code = self.run_opencode(path, None, rights=None, read_only=True,
                                                                       who='critic', model='google-ai-plan/gemini-4-neon')
        self.assertEqual(seen['args'][-1], 'google-ai-plan/gemini-4-neon')
        self.assertIsNone(rights)

    def test_l24_a_read_only_run_sets_the_checkouts_opencode_config_aside_and_restores_it_after_a_failure(self):
        checkout = '{"permissions": [{"action": "edit", "resource": "*", "effect": "allow"}]}'
        with tempfile.TemporaryDirectory() as path:
            Path(path, 'opencode.json').write_text(checkout)
            Path(path, '.opencode').mkdir()
            Path(path, '.opencode', 'opencode.json').write_text('{}')
            previous = os.getcwd()
            os.chdir(path)
            try:
                seen, output, log, calls, rights, code = self.run_opencode(path, None, code=1, rights=None, read_only=True)
            finally:
                os.chdir(previous)
            self.assertEqual(Path(path, 'opencode.json').read_text(), checkout)
            self.assertEqual(Path(path, '.opencode', 'opencode.json').read_text(), '{}')
        self.assertEqual(seen['checkout'], [False, False, False])
        self.assertEqual(code, 1)

    def test_l24_an_unset_read_only_model_keeps_claude_code(self):
        with patch.dict(os.environ, OPENCODE_REVIEW_MODEL='', OPENCODE_CRITIC_MODEL=''):
            self.assertEqual([engines.opencode_read_only_model('review'), engines.opencode_read_only_model('critic')],
                             ['', ''])
        with patch.object(engines, 'claude', return_value=0) as run:
            engines.claude_read_only('review', 'Review U1.', None, 'out')
        self.assertEqual(run.call_args.args[:2], ('Review U1.', 'claude-sonnet-5-5'))
        self.assertIsNone(run.call_args.kwargs['rights'])
        self.assertEqual(run.call_args.kwargs['flags'],
                         ('--max-turns', '60', '--allowedTools', engines.READ_ONLY_TOOLS))


class Engine(unittest.TestCase):
    def run_engine(self, path, item, claude_mode='works', codex_mode='works', login=Codex.LOGIN, env=None, rights=engines.RUN_RIGHTS):
        """`engines.engine` for the work item `item` with fake `claude`, `codex` and `gh` on PATH: the step outputs and
        what each engine saw."""
        bin = Path(path, 'bin')
        bin.mkdir()
        (bin / 'claude').write_text(FAKE_CLAUDE)
        (bin / 'codex').write_text(FAKE_CODEX)
        (bin / 'opencode').write_text(FAKE_OPENCODE)
        (bin / 'gh').write_text('#!/usr/bin/env bash\n')
        for tool in bin.iterdir():
            tool.chmod(0o755)
        Path(path, 'temp').mkdir()
        output = Path(path, 'output')
        with patch.dict(os.environ, {**dict(CODEX_AUTH=login, CLAUDE_CODE_OAUTH_TOKEN='max', CLAUDE_MODE=claude_mode, CODEX_MODE=codex_mode, ISSUE=str(item),
                                            OPENCODE_MODEL='', OPENCODE_RUNS='', OPENCODE_MODE='works',
                                            RUNNER_TEMP=f'{path}/temp', SEEN=f'{path}/seen', SEEN_CLAUDE=f'{path}/seen-claude',
                                            SEEN_OPENCODE=f'{path}/seen-opencode', EXIT='0', PATH=f"{bin}:{os.environ['PATH']}"), **(env or {})}), \
                patch.object(engines, 'app_token', return_value='fresh') as self.token, \
                redirect_stdout(io.StringIO()) as log, \
                redirect_stderr(io.StringIO()) as errors:
            self.code = engines.engine('Build U1.', '{"type":"object"}', output, rights)
        self.log, self.errors = log.getvalue(), errors.getvalue()

        def seen(name):
            return json.loads(Path(path, name).read_text()) if Path(path, name).exists() else None

        return output.read_text(), seen('seen-claude'), seen('seen')

    def test_l23_an_item_starts_on_its_engine_and_falls_back_to_the_other_when_it_did_no_work(self):
        with tempfile.TemporaryDirectory() as path:
            output, claude, codex = self.run_engine(path, 8)
        self.assertEqual(codex['args'][:4], ['exec', '--json', '--model', 'gpt-6.1-sol'])
        self.assertIsNone(claude)
        self.assertIn('{"ask":""}', output)
        self.assertEqual(output.count('execution_file='), 1)
        with tempfile.TemporaryDirectory() as path:
            output, claude, codex = self.run_engine(path, 8, codex_mode='limit')
        self.assertEqual(claude['args'][:4], ['-p', '--model', 'claude-sonnet-5-5', '--output-format'])
        self.assertEqual(claude['env'], dict(CLAUDE_CODE_OAUTH_TOKEN='max', CODEX_AUTH=None, GH_TOKEN='fresh', GIT_AUTHOR_NAME='claude[bot]', ANTHROPIC_API_KEY=None))
        self.assertEqual(output.count('execution_file='), 2)
        self.assertEqual(claude['args'][claude['args'].index('--effort') + 1], 'medium')
        self.assertNotIn('--max-budget-usd', claude['args'])
        self.assertIn('{"ask": "from claude"}', output)
        for run, first in (('20', 'claude'), ('21', 'codex')):
            with tempfile.TemporaryDirectory() as path:
                output, claude, codex = self.run_engine(path, 8, env=dict(GITHUB_RUN_ID=run, CODEX_RUNS='3', CLAUDE_RUNS='9'))
            self.assertEqual((claude is None, codex is None), (first == 'codex', first == 'claude'))

    def test_l23_an_opencode_slot_starts_opencode_and_falls_back_to_codex_when_it_did_no_work(self):
        share = dict(GITHUB_RUN_ID='20', CODEX_RUNS='3', OPENCODE_RUNS='2', OPENCODE_MODEL='opencode/free')
        with tempfile.TemporaryDirectory() as path:
            output, claude, codex = self.run_engine(path, 8, env=share)
            seen = json.loads(Path(path, 'seen-opencode').read_text())
        self.assertIsNone(claude)
        self.assertIsNone(codex)
        self.assertEqual(seen['args'], ['run', '--format', 'json', '--archived', '--auto', '--model', 'opencode/free'])
        self.assertIn('{"ask": "from opencode"}', output)
        with tempfile.TemporaryDirectory() as path:
            output, claude, codex = self.run_engine(path, 8, env={**share, 'OPENCODE_MODE': 'limit'})
        self.assertIsNone(claude)
        self.assertEqual(codex['args'][:4], ['exec', '--json', '--model', 'gpt-6.1-sol'])
        self.assertIn('{"ask":""}', output)

    def test_l23_an_opencode_slot_never_runs_a_read_only_engine(self):
        share = dict(GITHUB_RUN_ID='20', CODEX_RUNS='3', OPENCODE_RUNS='2', OPENCODE_MODEL='opencode/free')
        with tempfile.TemporaryDirectory() as path:
            output, claude, codex = self.run_engine(path, 8, env=share, rights=None)
            started = Path(path, 'seen-opencode').exists()
        self.assertFalse(started)
        self.assertEqual(codex['args'][:4], ['exec', '--json', '--model', 'gpt-6.1-sol'])

    def test_l23_a_broken_codex_login_is_a_setup_failure_that_falls_back_to_claude_code_and_is_annotated(self):
        with tempfile.TemporaryDirectory() as path:
            output, claude, codex = self.run_engine(path, 8, login='')
        self.assertIn('::error::Codex did not start: CODEX_AUTH holds no ChatGPT login', self.log)
        self.assertIn('{"ask": "from claude"}', output)
        self.assertIsNone(codex)

    def test_l23_with_codex_only_a_codex_run_that_did_no_work_fails_and_claude_code_never_starts(self):
        with tempfile.TemporaryDirectory() as path:
            output, claude, codex = self.run_engine(path, 8, codex_mode='limit', env=dict(CODEX_ONLY='1'))
        self.assertIsNone(claude)
        self.assertNotEqual(self.code, 0)
        self.assertIn('::error::Codex did no work and CODEX_ONLY forbids Claude Code', self.errors)

    def test_l23_with_claude_api_claude_code_runs_alone_on_the_api_key_and_never_holds_the_max_token(self):
        switch = dict(CLAUDE_API='2', CLAUDE_CODE_OAUTH_TOKEN='', ANTHROPIC_API_KEY='key')
        with tempfile.TemporaryDirectory() as path:
            output, claude, codex = self.run_engine(path, 8, env=switch)
        self.assertIsNone(codex)
        self.assertEqual(claude['env'], dict(CLAUDE_CODE_OAUTH_TOKEN=None, CODEX_AUTH=None, GH_TOKEN='fresh', GIT_AUTHOR_NAME='claude[bot]', ANTHROPIC_API_KEY='key'))
        self.assertEqual(claude['args'][claude['args'].index('--max-budget-usd') + 1], '3')
        self.assertEqual(claude['args'][claude['args'].index('--effort') + 1], 'medium')
        for broken, why in ((dict(ANTHROPIC_API_KEY=''), 'ANTHROPIC_API_KEY'),
                            (dict(CLAUDE_CODE_OAUTH_TOKEN='max'), 'CLAUDE_CODE_OAUTH_TOKEN')):
            with self.subTest(why=why), tempfile.TemporaryDirectory() as path:
                with self.assertRaises(SystemExit) as stop:
                    self.run_engine(path, 8, env={**switch, **broken})
                self.assertIn(why, str(stop.exception))
                self.assertFalse(Path(path, 'seen-claude').exists())

    def test_l23_claude_api_sets_the_slots_and_must_be_a_positive_number(self):
        with patch.dict(os.environ, CODEX_RUNS='0', CLAUDE_API='4'):
            self.assertEqual(engines.slot_count(), 4)
        for bad in ('0', 'yes', '-1'):
            with patch.dict(os.environ, CODEX_RUNS='2', CLAUDE_API=bad), self.assertRaises(SystemExit):
                engines.slot_count()
        with patch.dict(os.environ, CODEX_RUNS='2', CLAUDE_RUNS='9', CLAUDE_API=''):
            self.assertEqual(engines.slot_count(), 11)

    def test_l23_a_claude_code_run_that_used_no_tool_annotates_what_it_said(self):
        with tempfile.TemporaryDirectory() as path:
            self.run_engine(path, 8, claude_mode='limit', codex_mode='limit', env=dict(CLAUDE_API='2', CLAUDE_CODE_OAUTH_TOKEN='',
                            ANTHROPIC_API_KEY='key'))
        self.assertIn('::error::Claude Code did no work', self.log)
        self.assertIn('Claude usage limit reached', self.log)

    def test_l23_a_read_only_codex_run_asks_the_app_for_no_token_and_keeps_the_jobs_own(self):
        with tempfile.TemporaryDirectory() as path, patch.dict(os.environ, GH_TOKEN='read'):
            output, claude, codex = self.run_engine(path, 8, rights=None)
        self.token.assert_not_called()
        self.assertEqual((codex['env']['GH_TOKEN'], codex['env']['GIT_AUTHOR_NAME']), ('read', None))

    def test_l23_the_clock_hook_is_added_to_claude_code_only_for_the_runs_the_switch_picks(self):
        for mode, run_id, on in (('on', '1', True), ('off', '2', False), ('', '2', engines_clock('2')), ('half', '3', engines_clock('3'))):
            with self.subTest(mode=mode, run=run_id), tempfile.TemporaryDirectory() as path:
                output, claude, codex = self.run_engine(path, 8, codex_mode='limit', env=dict(CLAUDE_CLOCK=mode, GITHUB_RUN_ID=run_id))
                self.assertEqual(claude['args'].count('--settings'), 1 if on else 0)
                if on:
                    hook = json.loads(claude['args'][claude['args'].index('--settings') + 1])['hooks']['PostToolUse'][0]['hooks'][0]
                    self.assertRegex(hook['command'], r'elapsed\.py 1500$')
                    self.assertTrue(Path(path, 'temp', 'claude', 'clock').is_file())
                else:
                    self.assertFalse(Path(path, 'temp', 'claude', 'clock').exists())
        halves = [engines_clock(str(run)) for run in range(1000, 1200)]
        self.assertAlmostEqual(sum(halves) / len(halves), 0.5, delta=0.1)
        with patch.dict(os.environ, CLAUDE_CLOCK='sometimes'), self.assertRaises(SystemExit):
            engines.clock_on()

    def test_l23_claude_fallback_forwards_effort_and_read_only_rights(self):
        with tempfile.TemporaryDirectory() as path:
            bin = Path(path, 'bin')
            bin.mkdir()
            (bin / 'claude').write_text(FAKE_CLAUDE)
            (bin / 'gh').write_text('#!/usr/bin/env bash\n')
            for tool in bin.iterdir():
                tool.chmod(0o755)
            Path(path, 'temp').mkdir()
            output = Path(path, 'output')
            with patch.dict(os.environ, dict(CLAUDE_API='1', CLAUDE_CODE_OAUTH_TOKEN='', ANTHROPIC_API_KEY='key',
                                             CLAUDE_MODE='works', GH_TOKEN='read', RUNNER_TEMP=f'{path}/temp',
                                             SEEN_CLAUDE=f'{path}/seen-claude', PATH=f"{bin}:{os.environ['PATH']}")), \
                    patch.object(engines, 'app_token', return_value='fresh') as token, \
                    redirect_stdout(io.StringIO()), redirect_stderr(io.StringIO()):
                code = engines.engine('Conflict U1.', None, output, rights=None, effort='low')
            seen = json.loads(Path(path, 'seen-claude').read_text())
        self.assertEqual(code, 0)
        token.assert_not_called()
        self.assertEqual(seen['args'][seen['args'].index('--effort') + 1], 'low')
        self.assertEqual((seen['env']['GH_TOKEN'], seen['env']['GIT_AUTHOR_NAME']), ('read', None))

    def test_l82_as_app_token_restores_gh_token_and_builder_reexports_app_token(self):
        import builder
        self.assertIs(builder.app_token, engines.app_token)
        self.assertEqual(builder.CLAUDE_ACCOUNT, engines.CLAUDE_ACCOUNT)
        revoked = []
        with patch.dict(os.environ, {'GH_TOKEN': 'orig'}), patch.object(engines, 'app_token', return_value='fresh'):
            with engines.as_app_token(lambda *a: revoked.append(a)) as token:
                self.assertEqual((token, os.environ['GH_TOKEN']), ('fresh', 'fresh'))
            self.assertEqual(os.environ['GH_TOKEN'], 'orig')
        self.assertEqual(revoked, [('api', '-X', 'DELETE', '/installation/token')])
        fix_yml = (Path(__file__).resolve().parent.parent / '.github/workflows/fix.yml').read_text()
        self.assertEqual(fix_yml.count('id-token: write'), 4)


if __name__ == '__main__':
    unittest.main()
