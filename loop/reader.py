#!/usr/bin/env python3
"""L128: the `gh` a model run calls (`loop/bin/gh`). It runs the real `gh`, and leaves out of what the run reads each Issue, PR,
comment and review whose author is not `orders.trusted`, but for the title and body of a stranger's Issue the user accepted. A
command or path not named here is refused. Exit 1: refused.

It keeps an honest run from meeting a stranger's text; a run set on reading it can still call `curl`."""
import argparse
import json
import os
import re
import shutil
import subprocess
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
import orders  # noqa: E402

BIN = Path(__file__).resolve().parent / 'bin'
TEXT = {'title', 'titleHTML', 'body', 'bodyText', 'bodyHTML', 'body_text', 'body_html'}
THREADS = {'comments', 'reviews', 'latestReviews'}
COMMANDS = {'auth', 'cache', 'label', 'release', 'repo', 'run', 'variable', 'workflow', 'version', '--version', 'help', '--help'}
AUTHORED = re.compile(r'(?:issues|pulls|comments|events)(?:/.*)?|commits/[^/]+/(?:comments|pulls)')
PLAIN = re.compile(r'|(?:actions(?!/artifacts/[^/]+/zip)|branches|check-runs|check-suites|commits|compare(?!.*:)|contents|git|labels|license'
                   r'|readme|releases|rules|rulesets|statuses|tags)(?:/.*)?')
FIELDS = set("""query repository issue issues pullRequest pullRequests nodes edges node cursor totalCount pageInfo hasNextPage endCursor
    comments reviews reviewThreads reactions content user author login __typename databaseId id number url state stateReason title body
    bodyText createdAt updatedAt closedAt mergedAt merged isDraft isResolved isOutdated path line labels name mergeable headRefName
    headRefOid baseRefName isCrossRepository mergeCommit oid blockedBy blocking closedByPullRequestsReferences
    closingIssuesReferences""".split())
LISTED = 'number,state,title,url'
ACCEPTED_PATHS = re.compile(r'(?:comments|labels|reactions|assignees|sub_issues|dependencies/[^/]+)?')


class Refused(Exception):
    pass


def real():
    """The `gh` this one stands before: the first on PATH outside a `loop/bin`."""
    path = os.pathsep.join(entry for entry in os.environ.get('PATH', os.defpath).split(os.pathsep)
                           if Path(entry).resolve().parts[-2:] != BIN.parts[-2:])
    found = shutil.which('gh', path=path)
    if not found:
        raise Refused('no `gh` is installed')
    return found


def output(*args):
    """The real `gh *args`'s stdout; exits as it did when it failed."""
    run = subprocess.run([real(), *args], text=True, stdout=subprocess.PIPE)
    if run.returncode:
        sys.exit(run.returncode)
    return run.stdout


def documents(text):
    """The JSON values in `text`, one after another, as `gh api --paginate` prints pages."""
    decoder, found, at = json.JSONDecoder(), [], 0
    while text[at:].strip():
        at += len(text[at:]) - len(text[at:].lstrip())
        value, at = decoder.raw_decode(text, at)
        found.append(value)
    return found


def stranger(value):
    """Whether `value` is an Issue, PR, comment or review whose author is a stranger or not named, or an event about one."""
    if not isinstance(value, dict):
        return False
    if TEXT & value.keys():
        return not orders.trusted(orders.login(value.get('user') or value.get('author')))
    return stranger(value.get('issue'))


def cleaned(value):
    """`value` without each part that is a `stranger`'s: gone from a list, null elsewhere."""
    if isinstance(value, list):
        return [cleaned(part) for part in value if not stranger(part)]
    if isinstance(value, dict):
        return None if stranger(value) else {key: cleaned(part) for key, part in value.items()}
    return value


def show(value, query):
    """Print `value` as `gh` does: through the jq `query` when there is one, else as JSON."""
    text = json.dumps(value)
    if query is None:
        print(text)
        return
    code = subprocess.run(['jq', '-r', '-c', query], input=text, text=True).returncode
    if code:
        sys.exit(code)


def parsed(args, *options):
    """The values in `args` of the `options` (tuples of spellings that take a value), and what is left of `args`."""
    parser = argparse.ArgumentParser(add_help=False, allow_abbrev=False)
    for spellings in options:
        parser.add_argument(*spellings, action='append')
    return parser.parse_known_args(args)


VALUED = {'--method', '-X', '--raw-field', '-f', '--field', '-F', '--input', '--header', '-H', '--hostname', '--cache', '--preview', '-p'}
JSON, JQ, TEMPLATE, REPO = ('--json',), ('--jq', '-q'), ('--template', '-t'), ('--repo', '-R')


def elsewhere(repo):
    """Whether `repo` (`owner/name` or its URL) names another repository than this one."""
    here = os.environ.get('GITHUB_REPOSITORY', '').lower()
    return bool(here and repo) and '/'.join(repo.lower().removesuffix('.git').rstrip('/').split('/')[-2:]) != here


def refuse_unless_trusted(number):
    """Raise `Refused` for a stranger's Issue or PR `number`. For a stranger's Issue the user accepted, the title and body
    accepted, which are all a run sees of its text; else None. Below `issues/<n>` a run may then read only `ACCEPTED_PATHS`,
    none of which holds an earlier title."""
    def read(*args):
        return json.loads(output(*args))

    [issue] = orders.admit([read('api', f'repos/{{owner}}/{{repo}}/issues/{number}')], read)
    if not orders.work_issue(issue):
        raise Refused(f'#{number} was written by a stranger')
    return {'title': issue['title'], 'body': issue['body']} if issue.get('accepted') else None


def thread(number, pull):
    """The comments and reviews on `number` that are no stranger's, in REST's shape, oldest first."""
    paths = [f'issues/{number}/comments', *([f'pulls/{number}/reviews'] if pull else [])]
    pages = [page for path in paths for page in
             json.loads(output('api', f'repos/{{owner}}/{{repo}}/{path}?per_page=100', '--paginate', '--slurp'))]
    return [note for page in pages for note in page if orders.trusted(orders.filer(note))]


def view(kind, args):
    """`gh issue view` or `gh pr view`. `gh` names an App's comment as it would a person who took the App's name, so a comment
    counts by its id among the trusted ones REST lists."""
    given, rest = parsed(args, JSON, JQ, TEMPLATE, REPO)
    if elsewhere((given.repo or [''])[-1]):
        raise Refused('it is in another repository, where every author is a stranger')
    if given.template or {'--web', '-w'} & set(rest):
        raise Refused('use --json with --jq')
    noted = [arg for arg in rest if arg in ('--comments', '-c')]
    named = [arg for arg in rest if not arg.startswith('-')]
    link = re.fullmatch(r'(?:https://github\.com/([^/]+/[^/]+)/(?:issues|pull)/|#)?(\d+)(?:[#?/].*)?', named[0]) if named else None
    if link and link[1] and elsewhere(link[1]):
        raise Refused('it is in another repository, where every author is a stranger')
    number = link[2] if link else json.loads(output('pr', 'view', *named, '--json', 'number'))['number']
    accepted = refuse_unless_trusted(number)
    fields = [field for one in given.json or [] for field in one.split(',')]
    notes = thread(number, kind == 'pr') if noted or THREADS & set(fields) else []
    if not fields:
        if accepted:
            print(f"title: {accepted['title']}\nnumber: {number}\n--\n{accepted['body']}")
        else:
            print(output(kind, 'view', str(number)), end='')
        for note in notes:
            print(f"\n{orders.filer(note)}, {note.get('created_at') or note.get('submitted_at')}:\n{note['body']}")
        return 0
    seen, kept = json.loads(output(kind, 'view', str(number), '--json', ','.join(fields))), {note['node_id'] for note in notes}
    seen |= {key: value for key, value in (accepted or {}).items() if key in seen}
    show({key: [part for part in value if part.get('id') in kept] if key in THREADS else value for key, value in seen.items()},
         (given.jq or [None])[-1])
    return 0


def listing(command, args):
    """`gh issue list`, `gh pr list`, `gh search issues` or `gh search prs`."""
    given, rest = parsed(args, JSON, JQ, TEMPLATE, REPO)
    if command[0] != 'search' and elsewhere((given.repo or [''])[-1]):
        raise Refused('it is in another repository, where every author is a stranger')
    fields = (given.json or [LISTED])[-1].split(',')
    if given.template or {'--web', '-w'} & set(rest) or THREADS & set(fields):
        raise Refused('use --json with --jq, and read comments and reviews with `view`, one Issue or PR at a time')
    repo = ['--repo', given.repo[-1]] if given.repo else []
    found = json.loads(output(*command, *repo, '--json', ','.join(dict.fromkeys([*fields, 'author'])), *rest))
    kept = [{field: item[field] for field in fields} for item in found
            if orders.trusted(orders.login(item.get('author')))]
    if given.json:
        show(kept, (given.jq or [None])[-1])
    else:
        for item in kept:
            print('\t'.join(str(item[field]) for field in fields))
    return 0


def selection(query):
    """The names `query`, a GraphQL document, selects, without its strings, comments and arguments. Raises `Refused` when it renames
    a text field, since `cleaned` knows text by its name."""
    text = re.sub(r'""".*?"""|"(?:\\.|[^"\\])*"|#[^\n]*', ' ', query, flags=re.S)
    while (less := re.sub(r'\([^()]*\)', ' ', text)) != text:
        text = less
    if renamed := re.search(rf"\w+\s*:\s*({'|'.join(sorted(TEXT))})\b", text):
        raise Refused(f'`{renamed[1]}` may not be renamed')
    return set(re.findall(r'\w+|\.\.\.', re.sub(r'\w+\s*:', ' ', text)))


def check_graphql(sent):
    """Raise `Refused` unless `sent`, the fields of a GraphQL call, holds one inline query of known `FIELDS` or a mutation that asks
    for no text back."""
    queries = [field.split('=', 1)[1] for field in sent if field.startswith('query=')]
    if len(queries) != 1 or queries[0].startswith('@'):
        raise Refused('give one GraphQL query inline, as `-f query=...`')
    names = selection(queries[0])
    unknown = names & (TEXT | {'...'}) if re.match(r'\s*mutation\b', queries[0]) else names - FIELDS
    if unknown:
        raise Refused(f"this GraphQL call may not ask for {', '.join(sorted(unknown))}")


def reads(path):
    """How `gh api` may read `path`: `authored`, whose answer is `cleaned`, or `plain`, which holds no Issue, PR, comment or
    discussion. Raises `Refused` for any other path."""
    path = path.removeprefix('https://api.github.com').strip('/').split('?')[0]
    if path in ('rate_limit', 'user'):
        return 'plain'
    if path in ('search/issues', 'search/code', 'search/commits', 'search/repositories'):
        return 'authored'
    if (found := re.fullmatch(r'repos/([^/]+/[^/]+)/?(.*)', path)) and '%' not in path and '..' not in path.split('/'):
        if AUTHORED.fullmatch(found[2]) and ('{' in found[1] or not elsewhere(found[1])):
            return 'authored'
        if PLAIN.fullmatch(found[2]) and not AUTHORED.fullmatch(found[2]):
            return 'plain'
    raise Refused(f'`gh api {path}` is not a path a run may read')


def without_jq(args):
    """`args` as given, less `--jq` and its value: the query runs on what `cleaned` leaves."""
    kept, rest = [], iter(args)
    for arg in rest:
        if arg in JQ:
            next(rest, None)
        elif not arg.startswith(('--jq=', '-q')):
            kept.append(arg)
        if arg in VALUED:
            kept.append(next(rest, ''))
    return kept


def api(args):
    """`gh api`: a REST read goes by what `reads` says of its path, GraphQL by `check_graphql`, and the answer to a write is `cleaned`
    too. Only a write, or a trusted PR read as a diff, may answer with no JSON."""
    given, rest = parsed(args, JQ, TEMPLATE, ('--method', '-X'), ('--raw-field', '-f'), ('--field', '-F'), ('--input',),
                         ('--header', '-H'), ('--hostname',), ('--cache',), ('--preview', '-p'))
    path = next((arg for arg in rest if not arg.startswith('-')), '')
    sent = [*(given.raw_field or []), *(given.field or [])]
    method = (given.method or ['POST' if sent or given.input else 'GET'])[-1].upper()
    graphql = path.removeprefix('https://api.github.com').strip('/') == 'graphql'
    write = not graphql and method in ('POST', 'PATCH', 'PUT', 'DELETE')
    if graphql:
        check_graphql(sent)
    elif not write and reads(path) == 'plain':
        return passed(['api', *args])
    if given.template or {'-i', '--include', '--verbose'} & set(rest):
        raise Refused('use --jq, without the headers')
    accepted = None
    if not write and (about := re.search(r'/(?:issues|pulls)/(\d+)(?=[/?]|$)', path)):
        below = path[about.end():].split('?')[0].strip('/')
        if (accepted := refuse_unless_trusted(about[1])) and not ACCEPTED_PATHS.fullmatch(below):
            raise Refused(f"of a stranger's accepted Issue a run may not read `{below}`")
    text = output('api', *without_jq(args))
    try:
        found = documents(text)
    except ValueError:
        if not write and not re.search(r'/pulls/\d+$', path):
            raise Refused('its answer is no JSON, so its authors cannot be read') from None
        print(text, end='')
        return 0
    for value in found:
        if accepted and not below:
            value = {key: part for key, part in value.items() if key not in TEXT} | accepted
        else:
            value = cleaned(value)
        show(value, (given.jq or [None])[-1])
    return 0


def download(args):
    """`gh run download`, but not from a run of `strangers.yml`, whose artifact holds strangers' Issues."""
    number = next((arg for arg in args if arg.isdigit()), None)
    if not number:
        raise Refused('name the run to download from')
    if 'strangers.yml' in json.loads(output('api', f'repos/{{owner}}/{{repo}}/actions/runs/{number}'))['path']:
        raise Refused(f"run {number} holds strangers' Issues")
    return passed(['run', 'download', *args])


def passed(args):
    os.execv(real(), ['gh', *args])


def main(args):
    match args:
        case ['issue' | 'pr' as kind, 'view', *rest]:
            return view(kind, rest)
        case ['issue' | 'pr' as kind, 'list' | 'ls', *rest]:
            return listing([kind, 'list'], rest)
        case ['search', 'issues' | 'prs' as kind, *rest]:
            return listing(['search', kind], rest)
        case ['pr', 'diff' | 'checkout' | 'co', *rest] if number := next((arg for arg in rest if arg.isdigit()), None):
            refuse_unless_trusted(number)
            return passed(args)
        case ['api', *rest]:
            return api(rest)
        case ['run', 'download', *rest]:
            return download(rest)
        case ['issue' | 'pr', str(verb), *_] if verb != 'status' and not verb.startswith('-'):
            return passed(args)
        case ['search', 'code' | 'commits' | 'repos', *_]:
            return passed(args)
        case [str(command), *_] if command in COMMANDS:
            return passed(args)
    raise Refused(f"`gh {' '.join(args[:2])}` is not a command a run may use; name the subcommand before its flags")


if __name__ == '__main__':
    try:
        sys.exit(main(sys.argv[1:]))
    except Refused as why:
        print(f'gh: refused: {why}. A run reads only what the user and the loop wrote (L128).', file=sys.stderr)
        sys.exit(1)
