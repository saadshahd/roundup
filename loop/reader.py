#!/usr/bin/env python3
"""L128: the `gh` a model run calls (`loop/bin/gh`). It runs the real `gh`, and leaves out of what the run reads each Issue, PR,
comment and review whose author is not `orders.trusted`. A command that reads none passes through. Exit 1: refused.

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
TEXT = {'title', 'body', 'bodyText', 'bodyHTML', 'body_text', 'body_html'}
THREADS = {'comments', 'reviews', 'latestReviews'}
READS = re.compile(r'(?:^|/)(?:issues|pulls|comments|events|search)(?:[/?]|$)')
LISTED = 'number,state,title,url'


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


JSON, JQ, TEMPLATE, REPO = ('--json',), ('--jq', '-q'), ('--template', '-t'), ('--repo', '-R')


def elsewhere(repo):
    """Whether `repo` (`owner/name` or its URL) names another repository than this one."""
    here = os.environ.get('GITHUB_REPOSITORY', '').lower()
    return bool(here and repo) and '/'.join(repo.lower().removesuffix('.git').rstrip('/').split('/')[-2:]) != here


def refuse_unless_trusted(number):
    issue = json.loads(output('api', f'repos/{{owner}}/{{repo}}/issues/{number}'))
    if not orders.work_issue(issue):
        raise Refused(f'#{number} was written by a stranger')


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
        return passed([kind, 'view', *args])
    if given.template or {'--web', '-w'} & set(rest):
        raise Refused('use --json with --jq')
    noted = [arg for arg in rest if arg in ('--comments', '-c')]
    named = [arg for arg in rest if not arg.startswith('-')]
    link = re.fullmatch(r'(?:https://github\.com/([^/]+/[^/]+)/(?:issues|pull)/|#)?(\d+)(?:[#?/].*)?', named[0]) if named else None
    if link and link[1] and elsewhere(link[1]):
        return passed([kind, 'view', *args])
    number = link[2] if link else json.loads(output('pr', 'view', *named, '--json', 'number'))['number']
    refuse_unless_trusted(number)
    fields = [field for one in given.json or [] for field in one.split(',')]
    notes = thread(number, kind == 'pr') if noted or THREADS & set(fields) else []
    if not fields:
        print(output(kind, 'view', str(number)), end='')
        for note in notes:
            print(f"\n{orders.filer(note)}, {note.get('created_at') or note.get('submitted_at')}:\n{note['body']}")
        return 0
    seen, kept = json.loads(output(kind, 'view', str(number), '--json', ','.join(fields))), {note['node_id'] for note in notes}
    show({key: [part for part in value if part.get('id') in kept] if key in THREADS else value for key, value in seen.items()},
         (given.jq or [None])[-1])
    return 0


def listing(command, args):
    """`gh issue list`, `gh pr list`, `gh search issues` or `gh search prs`."""
    given, rest = parsed(args, JSON, JQ, TEMPLATE, REPO)
    if command[0] != 'search' and elsewhere((given.repo or [''])[-1]):
        return passed([*command, *args])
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


def api(args):
    """`gh api`: a write passes; a read of Issues, PRs, comments, events, a search or GraphQL is `cleaned`. Only a
    trusted PR, which may be read as a diff, may answer with no JSON."""
    given, rest = parsed(args, JQ, TEMPLATE, ('--method', '-X'), ('--raw-field', '-f'), ('--field', '-F'), ('--input',),
                         ('--header', '-H'), ('--hostname',), ('--cache',), ('--preview', '-p'))
    path = next((arg for arg in rest if not arg.startswith('-')), '')
    sent = [*(given.raw_field or []), *(given.field or [])]
    graphql = path.strip('/') == 'graphql'
    if graphql:
        if any(re.match(r'query=\s*mutation\b', field) for field in sent):
            return passed(['api', *args])
    elif (given.method or ['POST' if sent or given.input else 'GET'])[-1].upper() != 'GET' or not READS.search(path):
        return passed(['api', *args])
    repo = re.search(r'(?:^|/)repos/([^/{]+/[^/{]+)/', path)
    if repo and elsewhere(repo[1]):
        return passed(['api', *args])
    if given.template:
        raise Refused('use --jq')
    if about := re.search(r'/(?:issues|pulls)/(\d+)(?=[/?]|$)', path):
        refuse_unless_trusted(about[1])
    options = [part for name in ('method', 'raw_field', 'field', 'input', 'header', 'hostname', 'cache', 'preview')
               for value in getattr(given, name) or [] for part in (f"--{name.replace('_', '-')}", value)]
    text = output('api', *options, *rest)
    try:
        found = documents(text)
    except ValueError:
        if not re.search(r'/pulls/\d+$', path):
            raise Refused('its answer is no JSON, so its authors cannot be read') from None
        print(text, end='')
        return 0
    for value in found:
        show(cleaned(value), (given.jq or [None])[-1])
    return 0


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
        case ['issue' | 'pr', 'status', *_] | ['status', *_]:
            raise Refused('use `list`')
        case ['pr', 'diff' | 'checkout' | 'co', *rest] if number := next((arg for arg in rest if arg.isdigit()), None):
            refuse_unless_trusted(number)
            return passed(args)
        case ['api', *rest]:
            return api(rest)
    return passed(args)


if __name__ == '__main__':
    try:
        sys.exit(main(sys.argv[1:]))
    except Refused as why:
        print(f'gh: refused: {why}. A run reads only what the user and the loop wrote (L128).', file=sys.stderr)
        sys.exit(1)
