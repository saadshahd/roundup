import assert from 'node:assert/strict';
import { execFileSync, spawnSync } from 'node:child_process';
import { chmodSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { test } from 'node:test';
import { data, Evaluator, Lexer, Parser } from '@actions/expressions';
import { parse } from 'yaml';

const root = resolve(import.meta.dirname, '../..');

const workflow = parse(readFileSync(new URL('./check.yml', import.meta.url), 'utf8'));

const lanes = workflow.jobs.lanes;

const aggregate = lanes.steps.find(step => step.env?.NEEDS);

const dependencies = lanes.needs;

const success = Object.fromEntries(dependencies.map(name => [name, 'success']));

function gateRow(scenario, event, results, expected, row) {
  test(`${scenario}: ${event}, ${row}, exit ${expected}`, () => {
    const needs = Object.fromEntries(Object.entries(results).map(([name, result]) => [name, { result }]));

    const actual = spawnSync('bash', ['-e', '-o', 'pipefail', '-c', aggregate.run], {
      env: { ...process.env, NEEDS: JSON.stringify(needs), EVENT: event },
      encoding: 'utf8',
      timeout: 2000,
    });

    assert.equal(actual.status, expected,
      `expected exit ${expected}, actual ${actual.status}; signal=${actual.signal}; error=${actual.error}\nstdout:\n${actual.stdout}\nstderr:\n${actual.stderr}`);
  });
}

const dispatchSkips = ['first', 'daemon', 'bundle-build', 'cache', 'cache-sweep'];

gateRow('ci5915a_dispatch_accepts_only_the_packaging_skip', 'workflow_dispatch',
  { ...success, ...Object.fromEntries(dispatchSkips.map(name => [name, 'skipped'])) }, 0, 'only the push-only jobs skipped');

for (const name of dependencies.filter(name => !dispatchSkips.includes(name))) {
  gateRow('ci5915a_dispatch_accepts_only_the_packaging_skip', 'workflow_dispatch',
    { ...success, [name]: 'skipped' }, 1, `${name}=skipped`);
}

for (const event of ['workflow_dispatch', 'push', 'schedule', 'pull_request']) {
  for (const name of dependencies) {
    for (const result of ['failure', 'cancelled']) {
      gateRow('ci5915b_dispatch_rejects_failed_or_cancelled_dependencies', event, { ...success, [name]: result }, 1, `${name}=${result}`);
    }
  }
}

for (const event of ['push', 'schedule', 'pull_request']) {
  gateRow('ci5915c_push_and_pr_keep_required_results', event, success, 0, 'all successful');
  gateRow('test_ci8179d_planned_skips_pass', event,
    Object.fromEntries(dependencies.map(name => [name, name === 'plan' ? 'success' : 'skipped'])), 0, 'only plan successful');
  gateRow('test_ci8179d_planned_skips_pass', event, { ...success, plan: 'skipped' }, 1, 'plan=skipped');

  for (const name of dependencies.filter(name => name !== 'plan')) {
    gateRow('test_ci8179d_planned_skips_pass', event, { ...success, [name]: 'skipped' }, 0, `${name}=skipped`);
  }
}

const sha = '0123456789abcdef0123456789abcdef01234567';

function sandbox(name) {
  const dir = mkdtempSync(join(tmpdir(), `${name}-`));
  const bin = join(dir, 'bin');
  mkdirSync(bin);

  const stub = (command, body) => {
    writeFileSync(join(bin, command), `#!/bin/bash\n${body}\n`);
    chmodSync(join(bin, command), 0o755);
  };

  const env = {
    ...process.env, PATH: `${bin}:${process.env.PATH}`, STUB_DIR: dir, GITHUB_REPOSITORY: 'o/r', GITHUB_SHA: sha,
    GITHUB_OUTPUT: join(dir, 'output'), GITHUB_ENV: join(dir, 'env'), GITHUB_STEP_SUMMARY: join(dir, 'summary'),
    GITHUB_RUN_ID: '42', GITHUB_SERVER_URL: 'https://github.com', GH_TOKEN: 'x',
  };

  for (const file of ['output', 'env', 'summary', 'calls']) writeFileSync(join(dir, file), '');
  stub('sleep', 'exit 0');
  const read = file => readFileSync(join(dir, file), 'utf8');

  const run = (script, extra = {}, cwd = dir) => spawnSync('bash', ['-e', '-o', 'pipefail', '-c', script],
    { env: { ...env, ...extra }, cwd, encoding: 'utf8', timeout: 10000 });

  return { dir, stub, read, run, env, cleanup: () => rmSync(dir, { recursive: true, force: true }) };
}

// A `gh` that answers each command from $STUB_DIR/<command>.json through the `--jq` filter the script passed, as GitHub's
// answer would be filtered, and logs the call.
const GH = `[ "$2" != --paginate ] || set -- "$1" "\${@:3}"
echo "$*" >>"$STUB_DIR/calls"
case "$1 $2" in
  "api repos/o/r/actions/workflows/check.yml/runs"*) [ ! -e "$STUB_DIR/runs.fail" ] || exit 1; src=runs; \\
    filter='.'; case "$2" in *status=success*) filter='.workflow_runs |= map(select(.conclusion == "success"))';; esac;;
  "api repos/o/r/compare/"*) pair=\${2#*/compare/}; src=compare-\${pair%%...*}; [ ! -e "$STUB_DIR/compare.fail" ] || exit 1; filter='.';;
  "api repos/o/r/actions/runs/"*"/jobs"*) src=jobs; filter='.';;
  "api repos/o/r/actions/runs/"*) echo 2026-01-01T00:00:00Z; exit 0;;
  "run list") src=list; filter='.';;
  "run view") src=view; filter='.';;
  "issue list") src=issues; filter='.';;
  "run watch") exit "$(cat "$STUB_DIR/watch")";;
  *) exit 0;;
esac
expr=; while [ $# -gt 0 ]; do [ "$1" != --jq ] || expr=$2; shift; done
[ -e "$STUB_DIR/$src.json" ] || { echo '{"status":"diverged"}' >"$STUB_DIR/$src.json"; }
jq "$filter" "$STUB_DIR/$src.json" | jq -r "\${expr:-.}"`;

function git(cwd, ...args) {
  return execFileSync('git', ['-c', 'user.email=a@b', '-c', 'user.name=n', ...args], { cwd, encoding: 'utf8' }).trim();
}

// A repository of the shape `loop/affected.py` reads: two crates, the docs, and the script itself.
function fixture(box) {
  const repo = join(box.dir, 'repo');
  mkdirSync(join(repo, 'loop'), { recursive: true });
  mkdirSync(join(repo, 'apps/desktop'), { recursive: true });
  mkdirSync(join(repo, 'docs'));
  mkdirSync(join(repo, '.github/ci'), { recursive: true });

  for (const file of ['loop/affected.py', '.github/ci/plan.sh']) execFileSync('cp', [join(root, file), join(repo, file)]);
  writeFileSync(join(repo, 'Cargo.toml'), '[workspace]\nmembers = ["crates/*"]\nresolver = "2"\n');
  writeFileSync(join(repo, 'apps/desktop/package.json'), '{}\n');

  for (const crate of ['a', 'b']) {
    mkdirSync(join(repo, 'crates', crate, 'src'), { recursive: true });
    writeFileSync(join(repo, 'crates', crate, 'Cargo.toml'),
      `[package]\nname = "${crate}"\nversion = "0.1.0"\nedition = "2021"\n[lib]\npath = "src/lib.rs"\n`);
    writeFileSync(join(repo, 'crates', crate, 'src/lib.rs'), '');
  }

  git(repo, 'init', '-q', '-b', 'main');

  const commit = (message, file, text) => {
    writeFileSync(join(repo, file), text);
    git(repo, 'add', '-A');
    git(repo, 'commit', '-q', '-m', message);

    return git(repo, 'rev-parse', 'HEAD');
  };

  return { repo, commit };
}

function verdict(box, reason) {
  const step = workflow.jobs.check.steps.find(step => step.env?.REASON !== undefined);

  return box.run(step.run.replaceAll('${{ github.event_name }}', 'push'),
    { PLAN: 'success', LANES: 'success', SHA: sha, GITHUB_RUN_ATTEMPT: '1', REASON: reason }, root);
}

function history(box, { runs = [], ahead = {} } = {}) {
  writeFileSync(join(box.dir, 'runs.json'), JSON.stringify({
    workflow_runs: runs.map(([head_sha, conclusion]) => ({ head_sha, conclusion })) }));

  for (const [commit, count] of Object.entries(ahead)) {
    writeFileSync(join(box.dir, `compare-${commit}.json`), JSON.stringify({ status: 'ahead', ahead_by: count }));
  }

  box.stub('gh', GH);
  box.stub('git', 'echo "git $*" >>"$STUB_DIR/calls"');
}

const baseStep = workflow.jobs.plan.steps.find(step => step.id === 'base');

const baseScript = readFileSync(join(root, '.github/ci/base.sh'), 'utf8');

function planBase(box, extra = {}) {
  const result = box.run(baseScript, { EVENT: 'push', ...extra });
  assert.equal(result.status, 0, result.stderr);
  const output = Object.fromEntries(box.read('output').trim().split('\n').map(line => line.split(/=(.*)/s).slice(0, 2)));

  return { ...output, env: box.read('env'), calls: box.read('calls') };
}

test('test_ci8179a_base_is_the_newest_green_main_commit', () => {
  const box = sandbox('ci8179a');

  try {
    history(box, { runs: [['g2', 'success'], ['g1', 'success']], ahead: { g2: 3, g1: 5 } });
    const green = planBase(box);
    assert.equal(green.base, 'g2');
    assert.equal(green.depth, '5');
    assert.equal(green.reason, '');
    assert.equal(green.env, 'BASE=g2\n');
    assert.match(green.calls, new RegExp(`git fetch --no-tags --depth=5 origin ${sha}`));
    assert.match(green.calls, /status=success/);
  } finally {
    box.cleanup();
  }
});

test('test_ci8179a_a_red_run_leaves_the_base_where_it_was', () => {
  const box = sandbox('ci8179a-red');

  try {
    history(box, { runs: [['red', 'failure'], ['g1', 'success']], ahead: { red: 1, g1: 2 } });
    assert.equal(planBase(box).base, 'g1');
    box.run(': >"$STUB_DIR/env"');
    history(box, { runs: [['g1', 'success']], ahead: { g1: 1 } });
    assert.equal(planBase(box).base, 'g1');
  } finally {
    box.cleanup();
  }
});

test('test_ci8179a_no_green_commit_or_a_failed_read_tests_everything', () => {
  const box = sandbox('ci8179a-all');

  try {
    history(box, { runs: [['red', 'failure'], [sha, 'success']], ahead: { red: 1 } });
    const none = planBase(box);
    assert.equal(none.base, '');
    assert.match(none.reason, /no green main commit/);
    assert.equal(none.env, '');

    writeFileSync(join(box.dir, 'runs.fail'), '');
    assert.match(planBase(box).reason, /past check runs failed/);
    rmSync(join(box.dir, 'runs.fail'));

    history(box, { runs: [['g1', 'success']], ahead: { g1: 1 } });
    writeFileSync(join(box.dir, 'compare.fail'), '');
    const broken = planBase(box);
    assert.equal(broken.base, '');
    assert.match(broken.reason, /g1 failed/);
  } finally {
    box.cleanup();
  }
});

test('test_ci8179a_check_summary_says_why_everything_ran', () => {
  const box = sandbox('ci8179a-summary');

  try {
    writeFileSync(join(box.dir, 'jobs.json'), JSON.stringify({ jobs: [{ name: 'lanes', conclusion: 'success' }] }));
    box.stub('gh', GH);
    const result = verdict(box, 'no green main commit was found');
    assert.equal(result.status, 0, result.stderr);
    assert.match(box.read('summary'), /tested everything: no green main commit was found/);
  } finally {
    box.cleanup();
  }
});

test('test_ci8179b_a_replaced_merge_is_covered_by_the_next_selection', () => {
  const box = sandbox('ci8179b');

  try {
    const { repo, commit } = fixture(box);
    const green = commit('green', 'docs/n.md', 'n');
    commit('A, whose run was replaced', 'crates/a/src/lib.rs', '// a');
    const b = commit('B', 'docs/m.md', 'm');
    history(box, { runs: [[green, 'success']], ahead: { [green]: 2 } });
    const planned = planBase(box, { GITHUB_SHA: b });
    assert.equal(planned.base, green);
    const selected = execFileSync('python3', ['loop/affected.py', 'rust', planned.base], { cwd: repo, encoding: 'utf8' });
    assert.equal(selected.trim(), '-p a');
  } finally {
    box.cleanup();
  }
});

const planStep = workflow.jobs.plan.steps.find(step => step.id === 'plan');

function selection(repo, base) {
  const output = join(repo, '..', 'plan-output');
  writeFileSync(output, '');

  const result = spawnSync('bash', ['-e', '-o', 'pipefail', '-c', planStep.run],
    { env: { ...process.env, BASE: base, GITHUB_OUTPUT: output, CI3781_CACHE: '', RUSTUP_TOOLCHAIN: '' }, cwd: repo, encoding: 'utf8' });

  assert.equal(result.status, 0, result.stderr);

  return Object.fromEntries(readFileSync(output, 'utf8').trim().split('\n').map(line => line.split(/=(.*)/s).slice(0, 2)));
}

test('test_ci8179c_a_docs_only_merge_skips_the_lanes_and_passes', () => {
  const box = sandbox('ci8179c');

  try {
    const { repo, commit } = fixture(box);
    const green = commit('green', 'docs/n.md', 'n');
    commit('docs merge', 'docs/m.md', 'm');
    const docs = selection(repo, green);
    assert.equal(docs.rust, '');
    assert.equal(docs.web, '');
    assert.equal(docs.ping, '');

    commit('rust merge', 'crates/b/src/lib.rs', '// b');
    assert.equal(selection(repo, green).rust, 'true');

    const lanesRun = box.run(aggregate.run, {
      EVENT: 'push',
      NEEDS: JSON.stringify(Object.fromEntries(dependencies.map(name =>
        [name, { result: ['plan', 'daemon', 'cache', 'cache-sweep', 'bundle-build', 'observers'].includes(name) ? 'success' : 'skipped' }]))),
    });

    assert.equal(lanesRun.status, 0, lanesRun.stderr);

    writeFileSync(join(box.dir, 'jobs.json'), JSON.stringify({ jobs: [{ name: 'lanes', conclusion: 'success' }] }));
    box.stub('gh', GH);
    assert.equal(verdict(box, '').status, 0);
  } finally {
    box.cleanup();
  }
});

test('test_ci8179c_the_push_run_deepens_plan_and_the_lanes_to_the_base', () => {
  const depth = steps => steps.find(step => step.uses?.startsWith('actions/checkout'))?.with['fetch-depth'];

  for (const name of ['rust', 'mac', 'web']) {
    assert.match(String(depth(workflow.jobs[name].steps)), /needs\.plan\.outputs\.depth/, name);
    assert.match(String(workflow.jobs[name].env.BASE), /needs\.plan\.outputs\.base/, name);
  }

  assert.equal(baseStep.run, 'bash .github/ci/base.sh');
  assert.match(baseScript, /git fetch --no-tags --depth="\$depth" origin "\$GITHUB_SHA"/);
  assert.ok(workflow.jobs.plan.permissions.actions === 'read');
});

function evaluate(source, context) {
  const text = String(source).trim().replace(/^\$\{\{\s*|\s*\}\}$/g, '').replace(/!cancelled\(\)\s*&&/g, '');
  const expression = new Parser(new Lexer(text).lex().tokens, Object.keys(context), []).parse();

  return new Evaluator(expression, JSON.parse(JSON.stringify(context), data.reviver)).evaluate().coerceString() === 'true';
}

function jobsRunning(event, results = {}) {
  const github = { event_name: event, ref: 'refs/heads/main', event: {} };
  const outputs = { rust: 'true', web: 'true', ping: 'true', base: '' };
  const needs = new Proxy({}, { get: (_, name) => ({ result: results[name] ?? 'success', outputs }) });
  const context = { github, needs: Object.fromEntries(Object.keys(workflow.jobs).map(name => [name, needs[name]])) };

  return Object.entries(workflow.jobs).filter(([, job]) => job.if === undefined || evaluate(job.if, context)).map(([name]) => name);
}

test('spl1_a_spec_pr_with_no_web_lane_builds_no_daemon', () => {
  const daemon = (event_name, spec, web, empty = '') => evaluate(workflow.jobs.daemon.if,
    { github: { event_name, event: {} }, needs: { plan: { outputs: { spec, web, empty, daemon_hit: '', kept: '' } } } });

  assert.equal(daemon('pull_request', 'true', ''), false);
  assert.equal(daemon('pull_request', 'true', 'true'), true);
  assert.equal(daemon('pull_request', '', ''), true);
  assert.equal(daemon('push', '', ''), true);
  assert.equal(daemon('pull_request', '', '', 'true'), false);

  const box = sandbox('spl1');

  try {
    const { repo, commit } = fixture(box);
    execFileSync('cp', [join(root, 'loop/spec_only.py'), join(repo, 'loop/spec_only.py')]);
    mkdirSync(join(repo, 'scenarios'));
    const step = workflow.jobs.plan.steps.find(step => step.id === 'spec');

    const spec = base => {
      writeFileSync(join(box.dir, 'output'), '');
      const result = box.run(step.run, { BASE: base }, repo);
      assert.equal(result.status, 0, result.stderr);

      return box.read('output').trim();
    };

    const start = commit('start', 'docs/n.md', 'n');
    const specOnly = commit('spec', 'scenarios/a.md', 'a');
    assert.equal(spec(start), 'spec=true');
    const code = commit('code', 'crates/a/src/lib.rs', '// a');
    assert.equal(spec(code), 'spec=\nempty=true');
    assert.equal(spec(''), 'spec=');
    assert.equal(spec(start), 'spec=');
    assert.equal(spec(specOnly), 'spec=');
  } finally {
    box.cleanup();
  }
});

test('test_l82_a_builder_pr_runs_every_shard_after_one_fails', () => {
  for (const [event_name, head_ref, cancels] of [['pull_request', 'build/u1', false], ['pull_request', 'hand/u1', true], ['push', '', false]]) {
    for (const suite of ['rust', 'web']) {
      assert.equal(evaluate(workflow.jobs[suite].strategy['fail-fast'], { github: { event_name, head_ref } }), cancels, `${suite} ${event_name} ${head_ref}`);
    }
  }
});

test('test_ci8179e_the_nightly_runs_everything_and_publishes_nothing', () => {
  assert.equal(workflow.on.schedule.length, 1);
  assert.match(workflow.on.schedule[0].cron, /^\S+ \S+ \* \* \*$/);
  assert.equal(String(workflow.env.BASE).includes('schedule'), false);
  assert.equal(baseStep.if, "github.event_name == 'push'");

  const running = jobsRunning('schedule');

  for (const name of ['plan', 'daemon', 'cache', 'cache-sweep', 'rust', 'contracts', 'observers', 'mac-clippy', 'mac', 'web', 'chromium', 'lanes', 'check']) {
    assert.ok(running.includes(name), `${name} runs on the nightly`);
  }

  for (const name of ['bundle-build', 'bundle', 'publish', 'main-guard', 'first']) {
    assert.ok(!running.includes(name), `${name} does not run on the nightly`);
  }

  for (const name of ['bundle-build', 'bundle', 'publish', 'main-guard']) {
    assert.ok(jobsRunning('push').includes(name), `${name} still runs on a push`);
  }

  assert.ok(workflow.jobs.publish.steps.some(step => step.with?.name === 'stable-${{ env.DEV_VERSION }}'));
});

const nightly = workflow.jobs['nightly-red'];

const nightlyScript = readFileSync(join(root, '.github/ci/nightly-red.sh'), 'utf8');

function nightlyRed(watch, open) {
  const box = sandbox('ci8179f');

  try {
    box.stub('gh', GH);
    writeFileSync(join(box.dir, 'list.json'), JSON.stringify([{ databaseId: 777, createdAt: '2999-01-01T00:00:00Z' }]));
    writeFileSync(join(box.dir, 'view.json'), JSON.stringify({ jobs: [{ name: 'rust 1', conclusion: 'failure' }] }));
    writeFileSync(join(box.dir, 'issues.json'), JSON.stringify(open ? [{ title: `Red main: check ${sha.slice(0, 7)}` }] : []));
    writeFileSync(join(box.dir, 'watch'), String(watch));
    const result = box.run(nightlyScript);
    assert.equal(result.status, 0, result.stderr);
    const calls = box.read('calls').split('\n').filter(Boolean);

    return { calls, count: pattern => calls.filter(call => call.startsWith(pattern)).length, summary: box.read('summary') };
  } finally {
    box.cleanup();
  }
}

test('test_ci8179f_a_red_nightly_files_the_red_main_issue_once', () => {
  const twice = nightlyRed(1, false);
  assert.equal(twice.count('workflow run check.yml'), 1);
  assert.equal(twice.count('issue create'), 1);
  assert.match(twice.calls.join('\n'), /issue create --title Red main: check 0123456 --label loop:work/);
  assert.match(twice.calls.join('\n'), /Key: red-main-check-0123456/);
  assert.match(twice.calls.join('\n'), /- rust 1/);
  assert.equal(twice.count('workflow run build.yml'), 1);

  const recovered = nightlyRed(0, false);
  assert.equal(recovered.count('workflow run check.yml'), 1);
  assert.equal(recovered.count('issue create'), 0);

  assert.equal(nightlyRed(1, true).count('issue create'), 0);
});

test('test_ci8179f_only_a_red_nightly_starts_the_job', () => {
  assert.ok(jobsRunning('schedule', { lanes: 'failure' }).includes('nightly-red'));
  assert.ok(!jobsRunning('schedule', { lanes: 'success' }).includes('nightly-red'));
  assert.ok(!jobsRunning('push', { lanes: 'failure' }).includes('nightly-red'));
});

function evalRunsOn(source, context) {
  const text = String(source).trim().replace(/^\$\{\{\s*|\s*\}\}$/g, '');
  const expression = new Parser(new Lexer(text).lex().tokens, Object.keys(context), []).parse();
  const value = new Evaluator(expression, JSON.parse(JSON.stringify(context), data.reviver)).evaluate();

  return Array.isArray(value.v) ? value.v.map(item => item.value) : value.value;
}

test('test_l121_ovh_light_routing_guards_fork_prs_and_defaults_to_ubuntu', () => {
  const dir = join(root, '.github/workflows');

  const blocked = new Set([
    'first', 'bundle', 'bundle-build', 'rust', 'web', 'daemon', 'chromium', 'contracts', 'observers',
    'mac', 'mac-clippy', 'nightly-red', 'triage-run', 'sort-run', 'build', 'fix-run', 'review-run',
    'critic-run', 'lint', 'lint-web', 'lint-fix', 'lint-push', 'rules', 'sweep',
  ]);

  let routedCount = 0;

  for (const file of readdirSync(dir).filter(f => f.endsWith('.yml')).sort()) {
    const wf = parse(readFileSync(join(dir, file), 'utf8'));
    const hasPullRequest = Boolean(wf.on && Object.prototype.hasOwnProperty.call(wf.on, 'pull_request'));
    const hasPullRequestTarget = Boolean(wf.on && Object.prototype.hasOwnProperty.call(wf.on, 'pull_request_target'));

    for (const [jobName, job] of Object.entries(wf.jobs ?? {})) {
      const runsOn = String(job['runs-on'] ?? '');

      if (blocked.has(jobName)) {
        assert.equal(runsOn.includes('ovh-light'), false, `${file}:${jobName} must never route to ovh-light`);
      }

      if (!runsOn.includes('OVH_LIGHT')) continue;
      routedCount += 1;
      const ovh = ['self-hosted', 'linux', file === 'check.yml' && jobName === 'plan' ? 'ovh-plan' : 'ovh-light'];

      const base = {
        github: {
          repository: 'saadshahd/roundup',
          event_name: hasPullRequest ? 'pull_request' : hasPullRequestTarget ? 'pull_request_target' : 'workflow_dispatch',
          run_id: '42',
          run_attempt: '1',
          event: { pull_request: { head: { repo: { full_name: 'saadshahd/roundup' } } } },
        },
        inputs: { issue: '99' },
        vars: {},
      };

      assert.deepEqual(evalRunsOn(runsOn, base), ['ubuntu-24.04'], `${file}:${jobName} unset OVH_LIGHT`);
      assert.deepEqual(evalRunsOn(runsOn, { ...base, vars: { OVH_LIGHT: '0' } }), ['ubuntu-24.04'], `${file}:${jobName} OVH_LIGHT=0`);
      assert.deepEqual(evalRunsOn(runsOn, { ...base, vars: { OVH_LIGHT: '1' } }), ovh, `${file}:${jobName} OVH_LIGHT=1 trusted`);

      if (hasPullRequest || hasPullRequestTarget) {
        const prEvent = hasPullRequest ? 'pull_request' : 'pull_request_target';

        const fork = {
          ...base,
          github: { ...base.github, event_name: prEvent, event: { pull_request: { head: { repo: { full_name: 'evil/roundup' } } } } },
          vars: { OVH_LIGHT: '1' },
        };

        assert.deepEqual(evalRunsOn(runsOn, fork), ['ubuntu-24.04'], `${file}:${jobName} fork PR must never route to ovh-light`);

        if (hasPullRequest) {
          const push = { ...base, github: { ...base.github, event_name: 'push', event: {} }, vars: { OVH_LIGHT: '1' } };
          assert.deepEqual(evalRunsOn(runsOn, push), ovh, `${file}:${jobName} push with OVH_LIGHT=1`);
        }
      }

      if (runsOn.includes('BOXD_LIGHT')) {
        const boxd = evalRunsOn(runsOn, { ...base, vars: { OVH_LIGHT: '0', BOXD_LIGHT: '1' } });
        assert.equal(boxd[0], 'self-hosted', `${file}:${jobName} preserves BOXD_LIGHT`);
        assert.equal(boxd[1], 'boxd', `${file}:${jobName} preserves BOXD_LIGHT`);
      }
    }
  }

  assert.equal(routedCount, 24);
});

test('test_l34_l82_triage_and_fix_triggers_cut_churn', () => {
  const triage = parse(readFileSync(join(root, '.github/workflows/triage.yml'), 'utf8'));
  assert.equal(triage.on.workflow_run, undefined);
  assert.deepEqual(triage.on.issues.types, ['opened', 'reopened']);
  assert.ok(triage.on.schedule.length === 1);
  assert.ok(triage.on.workflow_dispatch);

  const fix = parse(readFileSync(join(root, '.github/workflows/fix.yml'), 'utf8'));
  assert.deepEqual(fix.on.workflow_run.branches, ['main', 'build/**']);
});

test('test_l128_no_strangers_event_starts_the_sorter_and_its_model_job_holds_no_github_right', () => {
  const sorter = parse(readFileSync(join(root, '.github/workflows/strangers.yml'), 'utf8'));
  assert.deepEqual(Object.keys(sorter.on).sort(), ['schedule', 'workflow_dispatch']);
  const holders = Object.entries(sorter.jobs).filter(([, job]) => JSON.stringify(job).includes('secrets.'));
  assert.deepEqual(holders.map(([name]) => name), ['sort-run']);
  const job = sorter.jobs['sort-run'];
  assert.deepEqual(job.permissions, { contents: 'read' });
  assert.ok(!/github\.token|GH_TOKEN|GITHUB_TOKEN|CLAUDE_API/.test(JSON.stringify(job)));
  assert.equal(job.steps.find(step => step.uses?.startsWith('actions/checkout')).with['persist-credentials'], false);
});

test('test_l128_the_reader_is_on_path_before_each_claude_action_step', () => {
  let actions = 0;

  for (const file of readdirSync(join(root, '.github/workflows')).filter(name => name.endsWith('.yml'))) {
    for (const [name, job] of Object.entries(parse(readFileSync(join(root, '.github/workflows', file), 'utf8')).jobs)) {
      const steps = job.steps ?? [];
      const model = steps.findIndex(step => step.uses?.startsWith('anthropics/claude-code-action'));

      if (model < 0) continue;
      actions += 1;
      assert.ok(steps.slice(0, model).some(step => /loop\/bin" >>"\$GITHUB_PATH"/.test(step.run ?? '')), `${file} ${name}`);
    }
  }

  assert.ok(actions > 0);
});

function evalTemplate(source, context) {
  return String(source).replace(/\$\{\{\s*(.*?)\s*\}\}/gs, (_, expr) => {
    const parsed = new Parser(new Lexer(expr).lex().tokens, Object.keys(context), []).parse();

    return new Evaluator(parsed, JSON.parse(JSON.stringify(context), data.reviver)).evaluate().coerceString();
  });
}

test('test_l24_l103_review_and_critic_run_in_parallel_with_pre_and_guard_forks_and_drafts', () => {
  for (const [file, runJob] of [['review.yml', 'review-run'], ['critic.yml', 'critic-run']]) {
    const wf = parse(readFileSync(join(root, '.github/workflows', file), 'utf8'));
    assert.equal(wf.on.workflow_run, undefined, `${file} must not wait on pre via workflow_run`);
    assert.deepEqual(wf.on.pull_request_target.types, ['opened', 'synchronize', 'reopened', 'ready_for_review'], file);
    assert.ok(wf.on.workflow_dispatch?.inputs?.pr && wf.on.workflow_dispatch?.inputs?.head, `${file} preserves workflow_dispatch`);

    const makeCtx = (eventName, pr = {}, inputs = {}) => ({
      github: {
        repository: 'saadshahd/roundup',
        event_name: eventName,
        run_id: '999',
        event: eventName === 'pull_request_target' ? { pull_request: pr } : {},
      },
      inputs,
    });

    const readySameRepo = makeCtx('pull_request_target', { number: 42, draft: false, head: { ref: 'build/x', repo: { full_name: 'saadshahd/roundup' } } });
    const draftSameRepo = makeCtx('pull_request_target', { number: 42, draft: true, head: { ref: 'build/x', repo: { full_name: 'saadshahd/roundup' } } });
    const readyFork = makeCtx('pull_request_target', { number: 42, draft: false, head: { ref: 'build/x', repo: { full_name: 'evil/roundup' } } });
    const dispatched = makeCtx('workflow_dispatch', {}, { pr: '42', head: 'a'.repeat(40), branch: 'build/x' });

    assert.equal(evaluate(wf.jobs.task.if, readySameRepo), true, `${file} runs for ready same-repo PR`);
    assert.equal(evaluate(wf.jobs.task.if, dispatched), true, `${file} runs for workflow_dispatch`);
    assert.equal(evaluate(wf.jobs.task.if, draftSameRepo), false, `${file} skips draft PR`);
    assert.equal(evaluate(wf.jobs.task.if, readyFork), false, `${file} skips fork PR`);

    const prefix = file.replace('.yml', '');
    assert.equal(evalTemplate(wf.concurrency.group, readySameRepo), `${prefix}-pr-42`);
    assert.equal(evalTemplate(wf.concurrency.group, dispatched), `${prefix}-pr-42`);
    assert.equal(evalTemplate(wf.concurrency.group, draftSameRepo), `${prefix}-skip-999`);
    assert.equal(evalTemplate(wf.concurrency.group, readyFork), `${prefix}-skip-999`);
    assert.equal(wf.concurrency['cancel-in-progress'], true);

    assert.equal(wf.jobs.task.steps[0].with.ref, 'main', `${file}:task checks out main`);
    assert.equal(wf.jobs.post.steps[0].with.ref, 'main', `${file}:post checks out main`);
    assert.deepEqual(wf.jobs[runJob].permissions, { contents: 'read', 'pull-requests': 'read', issues: 'read', actions: 'read' });
  }
});
