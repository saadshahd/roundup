"""L24, L103: whether a PR's new head keeps the verdict an earlier head got. It reads GitHub and writes nothing: `builder.py`
sets the statuses."""
import re
import subprocess
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
import engines  # noqa: E402
import orders  # noqa: E402

LINT_FIX_SUBJECT = 'Apply the safe lint fixes pre failed on'
LINT_FIX_EXTS = ('.js', '.jsx', '.ts', '.tsx', '.mjs', '.mts', '.cjs', '.cts', '.rs')
LINT_FIX_MESSAGE = re.compile(rf'\A{re.escape(LINT_FIX_SUBJECT)}\r?\n\r?\nAuthor-Agent: lint-fix-([1-9][0-9]*)\s*\Z')
MAX_LINT_FIX_CHAIN = 5

# L103: a test file is one the repo already names so: `.test.` files (`loop/affected.py`, `loop/rules.sh`), `*tests.rs` files
# and `tests/` folders (`tools/typed-calls/guard.sh`). Git heads a hunk inside an inline Rust `mod tests {` with that line,
# and rustfmt indents all of such a module: a hunk with a line at column 0 reaches code outside it.
TEST_PATH = re.compile(r'\.test\.[^/]+$|tests\.rs$|(?:^|/)tests/')
TEST_HUNK = re.compile(r'@@[^@]*@@ (?:pub(?:\([a-z]+\))? )?mod \w*tests \{')
OUTSIDE = re.compile(r'^[ +-]\S', re.M)
TEST_SUPPORT = re.compile(rf'{TEST_PATH.pattern}|Fixture\.tsx?$|(?:^|/)src/testing/')
ASSERTION = re.compile(r'\bassert|\bexpect\(')
SKIPPED = re.compile(r'\.(?:skip|only|todo)\b|#\[ignore')


def without_tests(diff):
    """`diff` less each file section whose paths are all test files (`TEST_PATH`), and each hunk in a Rust `mod tests` that
    holds no line outside it; a file left with no hunk goes too."""
    kept = []
    for section in re.split(r'^(?=diff --git )', diff, flags=re.M):
        paths = re.match(r'diff --git a/(.+?) b/(.+)', section)
        if paths and all(TEST_PATH.search(path) for path in paths.groups()):
            continue
        top, *hunks = re.split(r'^(?=@@ )', section, flags=re.M)
        left = [hunk for hunk in hunks if not (TEST_HUNK.match(hunk) and not OUTSIDE.search(hunk))]
        if not hunks or left:
            kept.append(top + ''.join(left))
    return ''.join(kept)


def patch_id(head, tests=True):
    """`git patch-id --stable` of the PR's diff at `head` against its merge base with `main`, without its test files unless
    `tests`; '' when GitHub gives none (HTTP 422 on #5484's 2.5 GB deletion) or nothing is left."""
    try:
        diff = orders.call('api', f'repos/{{owner}}/{{repo}}/compare/main...{head}', '-H', 'Accept: application/vnd.github.diff',
                           '--allow-escape-sequences')
    except subprocess.CalledProcessError:
        return ''
    diff = diff if tests else without_tests(diff)
    found = subprocess.run(['git', 'patch-id', '--stable'], input=diff, check=True, text=True, capture_output=True).stdout
    return found.split()[0] if found else ''


def only_tests(earlier, head):
    """Whether `head` is `earlier` plus commits with no merge that change only test files and test support
    (`TEST_SUPPORT`), delete none, add no skipped test and remove no more assertion lines than they add."""
    try:
        compared = orders.gh('api', f'repos/{{owner}}/{{repo}}/compare/{earlier}...{head}')
    except subprocess.CalledProcessError:
        return False
    commits, files = compared.get('commits') or [], compared.get('files') or []
    if compared.get('status') != 'ahead' or len(commits) != compared.get('total_commits') or not 0 < len(files) < 300:
        return False
    if any(len(commit.get('parents') or []) != 1 for commit in commits):
        return False
    removed, added = 0, []
    for changed in files:
        paths = [changed.get('filename', ''), changed.get('previous_filename') or changed.get('filename', '')]
        if changed.get('status') == 'removed' or not changed.get('patch') or not all(map(TEST_SUPPORT.search, paths)):
            return False
        for line in changed['patch'].splitlines():
            if line.startswith('+'):
                added.append(line)
            elif line.startswith('-') and ASSERTION.search(line):
                removed += 1
    return removed <= sum(bool(ASSERTION.search(line)) for line in added) and not any(map(SKIPPED.search, added))


def verified_lint_fix_run(run_id):
    """Whether `run_id` is a `fix.yml` `workflow_run` whose `lint-fix` job succeeded, `lint-push` is active or
    succeeded, and no `fix-run` model job ran."""
    try:
        run = orders.gh('api', f'repos/{{owner}}/{{repo}}/actions/runs/{run_id}')
        if run.get('path') != '.github/workflows/fix.yml' or run.get('event') != 'workflow_run':
            return False
        jobs = orders.gh('api', f'repos/{{owner}}/{{repo}}/actions/runs/{run_id}/jobs?per_page=100').get('jobs') or []
    except (subprocess.CalledProcessError, AttributeError):
        return False
    lint_fix_ok = any(j.get('name') == 'lint-fix' and j.get('conclusion') == 'success' for j in jobs)
    lint_push_ok = any(
        j.get('name') == 'lint-push'
        and (j.get('status') == 'in_progress' or (j.get('status') == 'completed' and j.get('conclusion') == 'success'))
        for j in jobs
    )
    model_ran = any(
        j.get('name') == 'fix-run'
        and (j.get('status') == 'in_progress' or (j.get('status') == 'completed' and j.get('conclusion') != 'skipped'))
        for j in jobs
    )
    return lint_fix_ok and lint_push_ok and not model_ran


def lint_fix_parent(sha):
    """Single parent SHA when `sha` is a verified automated `lint-fix` commit authored and committed by `CLAUDE_ACCOUNT`
    with `LINT_FIX_MESSAGE`, modifying only `LINT_FIX_EXTS` files from a verified `fix.yml` `lint-push` run; '' else."""
    try:
        commit = orders.gh('api', f'repos/{{owner}}/{{repo}}/commits/{sha}')
    except subprocess.CalledProcessError:
        return ''
    parents = commit.get('parents') or []
    if len(parents) != 1 or not parents[0].get('sha'):
        return ''
    bot_login, bot_email = engines.CLAUDE_ACCOUNT
    if (commit.get('author') or {}).get('login') != bot_login or (commit.get('committer') or {}).get('login') != bot_login:
        return ''
    meta = commit.get('commit') or {}
    if (meta.get('author') or {}).get('email') != bot_email or (meta.get('committer') or {}).get('email') != bot_email:
        return ''
    matched = LINT_FIX_MESSAGE.match(meta.get('message') or '')
    if not matched:
        return ''
    files = commit.get('files') or []
    if not files or len(files) >= 300:
        return ''
    if not all(f.get('filename', '').endswith(LINT_FIX_EXTS) and f.get('status') == 'modified' for f in files):
        return ''
    if not verified_lint_fix_run(matched[1]):
        return ''
    return parents[0]['sha']


def strip_lint_fixes(head):
    """Walk back across at most `MAX_LINT_FIX_CHAIN` consecutive verified `lint-fix` commits from `head`, returning
    `(base_sha, count)`."""
    current, count = head, 0
    while count < MAX_LINT_FIX_CHAIN and (parent := lint_fix_parent(current)):
        current, count = parent, count + 1
    return current, count


def stands_for(head, earlier, marker, allow_lint_fix=False):
    """Whether a `marker` comment (`VERDICT:` or `CRITIC:`) that names `earlier` holds for `head`: it names that head,
    the diff there has the same patch-id (L24), for a `VERDICT:` only tests changed since (`only_tests`), or (when
    `allow_lint_fix`) stripping consecutive verified `lint-fix` commits from `head` reaches `earlier` or its patch-id. For
    the design critic the diff leaves test files out (L103)."""
    if earlier == head:
        return True
    tests = marker != 'CRITIC:'
    now = patch_id(head, tests)
    if bool(now) and patch_id(earlier, tests) == now:
        return True
    if marker == 'VERDICT:' and only_tests(earlier, head):
        return True
    if not allow_lint_fix:
        return False
    base, steps = strip_lint_fixes(head)
    if not steps:
        return False
    if base == earlier:
        return True
    base_pid = patch_id(base, tests)
    return bool(base_pid) and patch_id(earlier, tests) == base_pid


def carried_approval(current, marker):
    """L24, L103: `(earlier_head, via_lint_fix)` when `current['headRefOid']` keeps an earlier `marker` approval by
    patch-id match (formatting-only fix or merge of main) or verified automated `lint-fix` chain; `('', False)` else.
    A newer non-approve verdict on the same effective head or diff blocks carrying an older approval."""
    head = current['headRefOid']
    notes = orders.marked(current['number'], marker)
    if not any(note['body'].startswith(f'{marker} approve') for note in notes):
        return '', False
    now = patch_id(head)
    stripped, base_pid, pids = None, None, {}

    def pid(sha):
        if sha not in pids:
            pids[sha] = patch_id(sha)
        return pids[sha]

    for note in reversed(notes):
        earlier = orders.field(note['body'], 'Head', '')
        if not earlier:
            continue
        approved = note['body'].startswith(f'{marker} approve')
        if earlier == head:
            return (earlier, False) if approved else ('', False)
        if now and pid(earlier) == now:
            return (earlier, False) if approved else ('', False)
        if marker == 'VERDICT:' and only_tests(earlier, head):
            return (earlier, False) if approved else ('', False)
        if stripped is None:
            stripped = strip_lint_fixes(head)
        base, steps = stripped
        if steps:
            if earlier == base:
                return (earlier, True) if approved else ('', False)
            if base_pid is None:
                base_pid = pid(base)
            if base_pid and pid(earlier) == base_pid:
                return (earlier, True) if approved else ('', False)
    return '', False


def approved_before(current, marker):
    """The head an earlier `marker` approval names whose diff matches `current['headRefOid']` by patch-id or verified
    `lint-fix` chain (L24); '' for none."""
    return carried_approval(current, marker)[0]


def over_tests(current):
    """L103: (verdict, head) of the last `CRITIC:` comment when it names another head than the PR's whose diff differs from
    the PR's head's only in test files (`stands_for`); None for no comment, one on this head (a rerun judges again), or a
    head with changes beyond tests."""
    notes = orders.marked(current['number'], 'CRITIC:')
    earlier = orders.field(notes[-1]['body'], 'Head', '') if notes else ''
    if not earlier or earlier == current['headRefOid'] or not stands_for(current['headRefOid'], earlier, 'CRITIC:'):
        return None
    return ('approve' if notes[-1]['body'].startswith('CRITIC: approve') else 'reject'), earlier


def open_reject(head, criticisms, answered):
    """Whether the last `CRITIC:` comment rejects `head` and no fix run began since: it names `head` and was posted after
    the fix run that began at `answered`, or it names a head whose diff differs from `head`'s only in test files (L103), the
    reject `over_tests` carried to `head` with a status and no comment."""
    if not criticisms or not criticisms[-1]['body'].startswith('CRITIC: reject'):
        return False
    earlier = orders.field(criticisms[-1]['body'], 'Head', '')
    if earlier == head:
        return orders.created(criticisms[-1]['created_at']) > answered
    return stands_for(head, earlier, 'CRITIC:')
