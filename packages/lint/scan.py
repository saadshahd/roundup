"""Real-tool lint inventory and merge-base ratchet (T3797a)."""
import argparse
from collections import Counter
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
DEBT = 'packages/lint/debt.json'
# Function-size rules measured per production function; a row's ceiling is the measured value (T3797a).
FUNCTION_RULES = {
    'eslint(complexity)': r'complexity of (\d+)',
    'sonarjs(cognitive-complexity)': r'from (\d+) to',
    'eslint(max-lines-per-function)': r'\((\d+)\)',
}
# State-holder lints (U6416): existing sites are exact debt; later Issues move them to a store or a queue.
HOLDER_RULES = ('anti-slop(no-signal-poke)', 'anti-slop(no-promise-chain-queue)', 'anti-slop(no-draft-bypass)', 'anti-slop(no-raw-listener)', 'anti-slop(no-document-query)', 'anti-slop(no-repair-effect)', 'anti-slop(no-json-equality)', 'anti-slop(no-null-component)', 'anti-slop(no-stale-counter)')
TESTS = re.compile(r'\.test\.tsx?$|/testing/|/perf/')
SECTIONS = {'web': ['size', 'ast', 'typos', 'ruff', 'comments'], 'rust': ['dependencies']}
LATE = ('oxlint', 'comments')


def run(args, root, statuses=(0,)):
    result = subprocess.run([str(a) for a in args], cwd=root, capture_output=True, text=True, timeout=180)
    if result.returncode not in statuses:
        raise RuntimeError(f'{args[0]} (exit {result.returncode}): {result.stderr or result.stdout}')
    return result


def binary(name):
    matches = list((HERE / '.tools').glob(f'*/{name}'))
    if len(matches) != 1:
        raise RuntimeError(f'{name}: run python3 packages/lint/setup.py {"rust" if name == "cargo-deny" else "web"}')
    return matches[0]


def tracked(root):
    return run(['git', 'ls-files', '-z'], root).stdout.rstrip('\0').split('\0')


def is_generated(root, path, data, attributes):
    # Same predicate as Check 3's generated(), using the checked tree, not staged changes.
    name = Path(path).name
    lock = re.search(r'\.lock($|b$|\.)|-lock\.', name) or name in ('npm-shrinkwrap.json', 'Package.resolved', 'go.sum')
    return (path == 'packages/lint/debt.json'  # the recorded inventory itself, rewritten by --record
            or '/vendor/' in f'/{path}' or '/node_modules/' in f'/{path}' or lock
            or attributes.get(path, False)
            or re.search(rb'@generated|Code generated .*DO NOT EDIT', b'\n'.join(data.split(b'\n')[:5])))


def attributes(root, paths):
    result = subprocess.run(['git', 'check-attr', '-z', '--stdin', 'linguist-generated', 'linguist-vendored'],
                            input='\0'.join(paths) + '\0', cwd=root, capture_output=True, text=True, check=True, timeout=30)
    fields = result.stdout.rstrip('\0').split('\0')
    result = {fields[i]: True for i in range(0, len(fields), 3) if fields[i + 2].startswith(('set', 'true'))}
    empty = run(['git', 'hash-object', '-w', '-t', 'tree', '/dev/null'], root).stdout.strip()
    stats = run(['git', 'diff', '--numstat', '-z', '--no-renames', '--no-ext-diff', '--no-textconv', empty, '--'], root).stdout
    for stat in stats.rstrip('\0').split('\0'):
        if stat.startswith('-\t-\t'):
            result[stat.split('\t', 2)[2]] = True
    return result


def occurrences(rows):
    seen = Counter()
    result = []
    for rule, path, source, detail, location, *ceiling in rows:
        key = (rule, path, source, detail)
        seen[key] += 1
        result.append({'rule': rule, 'path': path, 'source': source, 'detail': detail, 'occurrence': seen[key], 'location': location, **({'ceiling': ceiling[0]} if ceiling else {})})
    return sorted(result, key=lambda row: json.dumps(row, sort_keys=True))


def inventory(section, root):
    print(f'lint: {section} ({dict(size="Git newline cap", ast="ast-grep 0.51.0", typos="typos 1.51.1", ruff="Ruff 0.17.2", oxlint="Oxlint 1.86.0 with eslint-plugin-solid 0.18.1 and tsgolint", dependencies="cargo-deny 0.20.2", comments="ast-grep 0.51.0")[section]})', file=sys.stderr)
    paths = tracked(root)
    if section == 'size':
        attrs = attributes(root, paths)
        result = []
        for path in paths:
            file = root / path
            if not file.is_symlink() and not file.is_file():
                continue
            data = os.fsencode(os.readlink(file)) if file.is_symlink() else file.read_bytes()
            count = data.count(b'\n')
            if count > 1000 and not is_generated(root, path, data, attrs):
                result.append({'path': path, 'ceiling': count})
        return result
    if section == 'ast':
        properties = json.loads((HERE.parent.parent / 'node_modules/mdn-data/css/properties.json').read_text())
        names = list(properties)
        names += [re.sub(r'-([a-z])', lambda match: match[1].upper(), name) for name in properties]
        css = '(--[a-zA-Z_][a-zA-Z0-9_-]*|' + '|'.join(re.escape(name) for name in sorted(set(names))) + ')'
        rules = json.loads((HERE / 'rules.json').read_text())
        attrs = attributes(root, paths)
        rows = []
        # B6506: a Message's kind is its `payload`, so the messages crate never reads it back out of a body prefix.
        # N22: a store crate never names the Project file, probes `sqlite_schema` or opens a schema itself.
        # Todos, Pads and Messages join the list as their Issues (#6538, #6539, #6540) land.
        owned = tuple(f'crates/{crate}/src/' for crate in ('provenance',))
        for ext, language, ids, scope in [('.rs', 'Rust', ['sleep-poll'], ''), ('.rs', 'Rust', ['prefix-read'], 'crates/messages/src/'), ('.rs', 'Rust', ['one-schema-owner'], owned), ('.ts', 'TypeScript', ['dom-clone', 'style-override'], ''), ('.tsx', 'Tsx', ['dom-clone', 'style-override'], '')]:
            files = [p for p in paths if p.endswith(ext) and p.startswith(scope) and (root / p).is_file() and not is_generated(root, p, (root / p).read_bytes(), attrs)]
            if not files:
                continue
            config = '\n---\n'.join(json.dumps({'id': key, 'language': language, 'message': key, 'severity': 'error', 'rule': rules[key]}) for key in ids).replace('$CSS_PROPERTY', json.dumps(css)[1:-1])
            # Bound argv size without changing which tracked files are scanned.
            for start in range(0, len(files), 150):
                output = run([HERE.parent.parent / 'node_modules/.bin/ast-grep', 'scan', '--inline-rules', config, '--json=compact', '--no-ignore=hidden', '--no-ignore=dot', '--no-ignore=exclude', '--no-ignore=global', '--no-ignore=parent', '--no-ignore=vcs', '--', *files[start:start+150]], root, (0, 1))
                for match in json.loads(output.stdout):
                    rows.append((match['ruleId'], match['file'], match['text'], '', str(match['range']['start']['line'] + 1) + ':' + str(match['range']['start']['column'] + 1)))
        return occurrences(rows)
    if section == 'typos':
        output = run([binary('typos'), '--isolated', '--config', HERE / 'typos.toml', '--format', 'json', '.'], root, (0, 2))
        if output.stderr.strip():
            raise RuntimeError(f'typos: {output.stderr}')
        rows = []
        for line in output.stdout.splitlines():
            match = json.loads(line)
            if match['type'] == 'binary_file':
                continue
            if match['type'] != 'typo':
                raise RuntimeError(f'typos: {line}')
            path = match['path'].removeprefix('./')
            source = (root / path).read_text().splitlines()[match['line_num'] - 1] if 'line_num' in match else path
            rows.append(('typos', path, source, f'{match["byte_offset"]}:{match["typo"]}', str(match.get('line_num', 'filename')) + ':' + str(match['byte_offset'])))
        if output.returncode == 2 and not rows:
            raise RuntimeError(f'typos: {output.stderr or output.stdout}')
        return occurrences(rows)
    if section == 'ruff':
        output = run([binary('ruff'), 'check', 'loop', '--isolated', '--no-respect-gitignore', '--select', 'E4,E7,E9,F', '--output-format', 'json'], root, (0, 1))
        rows = []
        for match in json.loads(output.stdout):
            path = str(Path(match['filename']).relative_to(root))
            source = '\n'.join((root / path).read_text().splitlines()[match['location']['row'] - 1:match['end_location']['row']])
            rows.append((match['code'], path, source, f'{match["location"]["column"]}:{match["end_location"]["column"]}', str(match['location']['row']) + ':' + str(match['location']['column'])))
        return occurrences(rows)
    if section == 'oxlint':
        # The same configured run as `pnpm lint`; only the Solid and exhaustiveness diagnostics are debt here.
        os.environ.setdefault('OXLINT_TSGOLINT_PATH', str(HERE.parent.parent / 'node_modules/.bin/tsgolint'))
        output = run([HERE.parent.parent / 'node_modules/.bin/oxlint', '--type-aware', '-A', 'correctness', '-f', 'json', 'apps/desktop/src'], root, (0, 1))
        rows = []
        for match in json.loads(output.stdout)['diagnostics']:
            if not re.match(r'solid\(|typescript\(switch-exhaustiveness-check\)$', match['code']) and match['code'] not in HOLDER_RULES:
                continue
            span = match['labels'][0]['span']
            data = (root / match['filename']).read_bytes()
            source = data[span['offset']:span['offset'] + span['length']].decode(errors='replace')
            rows.append((match['code'], match['filename'], source, match['message'], f'{span["line"]}:{span["column"]}'))
        result = occurrences(rows)
        output = run([HERE.parent.parent / 'node_modules/.bin/oxlint', '-c', HERE / 'complexity.oxlintrc.json', '-f', 'json', 'apps/desktop/src'], root, (0, 1))
        rows = []
        lines = {}
        for match in json.loads(output.stdout)['diagnostics']:
            if match['code'] not in FUNCTION_RULES or TESTS.search(match['filename']):
                continue
            span = match['labels'][0]['span']
            lines.setdefault(match['filename'], (root / match['filename']).read_text().split('\n'))
            rows.append((match['code'], match['filename'], lines[match['filename']][span['line'] - 1].strip(), '', f'{span["line"]}:{span["column"]}', int(re.search(FUNCTION_RULES[match['code']], match['message'])[1])))
        # The measured value is the ceiling, never part of the identity.
        return result + occurrences(rows)
    if section == 'comments':
        import comments
        return comments.inventory(root, run, HERE.parent.parent / 'node_modules/.bin/ast-grep', paths, attributes(root, paths), is_generated)
    if section == 'dependencies':
        from dependencies import inventory as dependencies
        return dependencies(root, run, binary('cargo-deny'))
    raise ValueError(section)


def identity(row):
    return json.dumps({k: v for k, v in row.items() if k not in ('reason', 'ceiling', 'location')}, sort_keys=True)


def compare(actual, allowed, label, subset=False, excused=lambda kind, row: False):
    errors = []
    permitted = {identity(row): row for row in allowed}
    observed = {identity(row): row for row in actual}
    if len(permitted) != len(allowed) or len(observed) != len(actual):
        raise ValueError(f'{label}: duplicate exception identity')

    def report(kind, row, message):
        if excused(kind, row):
            print(f'{message} (advisory, not failing this PR)', file=sys.stderr)
        else:
            errors.append(message)

    for key, row in observed.items():
        if key not in permitted:
            report('new', row, f'{label}: new exception/match {key}' + ((f' measured {row["ceiling"]}, above the threshold' if 'rule' in row else f' measured {row["ceiling"]} comment lines, none allowed' if label.startswith('comments') else f' measured {row["ceiling"]} newlines, ceiling 1000') if 'ceiling' in row else f' at {row.get("location", "graph")}'))
        elif row.get('ceiling', 0) > permitted[key].get('ceiling', 0):
            errors.append(f'{label}: raised {"comment" if label.startswith("comments") else "size"} ceiling {row["path"]}: {row["ceiling"]} > {permitted[key]["ceiling"]}')
        elif not subset and row.get('ceiling') != permitted[key].get('ceiling'):
            errors.append(f'{label}: shrink ceiling to actual {row["path"]}: {row["ceiling"]}')
    if not subset:
        for key in permitted.keys() - observed.keys():
            report('stale', permitted[key], f'{label}: stale exception {key}')
    return errors


def advisory_excuse(root, base):
    """The advisory database moves under an unchanged graph: a PR is no failure for a match it did not bring (T3797a)."""
    if run(['git', 'rev-parse', 'HEAD'], root).stdout.strip() == base:
        return lambda kind, row: False
    unchanged = run(['git', 'diff', '--quiet', base, '--', 'Cargo.lock'], root, (0, 1)).returncode == 0
    lock = run(['git', 'show', f'{base}:Cargo.lock'], root, (0, 128)).stdout
    on_base = set(re.findall(r'name = "([^"]+)"\nversion = "([^"]+)"', lock))

    def excused(kind, row):
        if not row.get('rule', '').startswith('RUSTSEC-'):
            return False
        # A stale row goes when the lock is unchanged; a changed lock must drop it or keep it matched.
        return unchanged or (kind == 'new' and (row['crate'], row['version']) in on_base)
    return excused


def load(text):
    debt = json.loads(text)
    for late in LATE:
        debt.setdefault(late, [])
    if set(debt) - set(LATE) != {'size', 'ast', 'typos', 'ruff', 'dependencies'}:
        raise ValueError('baseline: expected all five inventories')
    for section, rows in debt.items():
        if not isinstance(rows, list) or any(not row.get('reason', '').strip() for row in rows):
            raise ValueError(f'baseline {section}: every exception needs a reason')
    return debt


def main():
    parser = argparse.ArgumentParser(__doc__)
    parser.add_argument('section', choices=[*SECTIONS, 'size', 'ast', 'typos', 'ruff', 'oxlint', 'comments', 'dependencies'])
    parser.add_argument('--root', type=Path, default=Path.cwd())
    parser.add_argument('--base', default='origin/main')
    parser.add_argument('--record', action='store_true', help='print current inventory; never authorizes an exception')
    parser.add_argument('--measure', action='store_true', help='comments only: print the lines deleting every comment would shed')
    parser.add_argument('--list', metavar='FOLDER', help='comments only: print every comment under a folder')
    args = parser.parse_args()
    root = args.root.resolve()
    if args.measure or args.list:
        import comments
        paths = tracked(root)
        tool = (run, HERE.parent.parent / 'node_modules/.bin/ast-grep', paths, attributes(root, paths), is_generated)
        print(comments.table(comments.measure(root, *tool)) if args.measure else '\n'.join(comments.listing(root, *tool, args.list)))
        return 0
    sections = SECTIONS.get(args.section, [args.section])
    actual = {section: inventory(section, root) for section in sections}
    if args.record:
        print(json.dumps(actual, indent=2))
        return 0
    debt = load((root / DEBT).read_text())
    base = run(['git', 'merge-base', 'HEAD', args.base], root).stdout.strip()
    names = run(['git', 'ls-tree', '--name-only', base, DEBT], root).stdout.strip()
    errors = []
    # A lint the merge base never recorded has no base inventory to be a subset of; its first PR records it.
    unrecorded = set(LATE) if not names else {late for late in LATE if late not in json.loads(run(['git', 'show', f'{base}:{DEBT}'], root).stdout)}
    if names:
        old = load(run(['git', 'show', f'{base}:{DEBT}'], root).stdout)
    else:
        # Bootstrap is proved by scanning the actual unchanged merge base, never by trusting a snapshot.
        with tempfile.TemporaryDirectory(prefix='lint-base-') as directory:
            checkout = Path(directory).resolve() / 'base'
            run(['git', 'worktree', 'add', '--detach', checkout, base], root)
            try:
                old = {section: inventory(section, checkout) for section in sections if section not in unrecorded}
            finally:
                run(['git', 'worktree', 'remove', '--force', checkout], root)
    # A file the PR renamed keeps its debt: compare the merge base's rows at their new paths.
    renames = dict(line.split('\t')[1:] for line in run(['git', 'diff', '--name-status', '-M', base], root).stdout.splitlines() if line.startswith('R'))
    old = {section: [{**row, 'path': renames.get(row['path'], row['path'])} if 'path' in row else row for row in rows] for section, rows in old.items()}
    # A function renamed within its file keeps its row: a merge-base row of the same rule and path, with a ceiling no lower, stands for it.
    for section, rows in debt.items():
        base_rows = old.get(section, [])
        known = {identity(row) for row in base_rows}
        taken = {identity(row) for row in rows}

        for row in rows:
            if row.get('rule') not in FUNCTION_RULES or identity(row) in known:
                continue

            stand = next((prior for prior in base_rows if identity(prior) not in taken and prior.get('rule') == row['rule'] and prior.get('path') == row['path'] and prior.get('ceiling', 0) >= row.get('ceiling', 0)), None)

            if stand:
                base_rows[base_rows.index(stand)] = {**stand, 'source': row['source']}
                known.add(identity(row))

    # Likewise a function-size rule the merge base holds no row of: its first PR records it.
    first = {rule for rule in (*FUNCTION_RULES, *HOLDER_RULES) if not any(row.get('rule') == rule for row in old.get('oxlint', []))}
    import comments as comment_lint
    first_lines = 'comments' in old and not any(comment_lint.leader(row['path']) for row in old['comments'])
    excused = advisory_excuse(root, base)
    for section in sections:
        if section not in unrecorded:
            errors.extend(compare([row for row in debt[section] if row.get('rule') not in first and not (first_lines and section == 'comments' and comment_lint.leader(row['path']))], old[section], f'{section} merge-base', subset=True))
        errors.extend(compare(actual[section], debt[section], section, excused=excused))
        if section == 'comments':
            print(f'baseline debt: comments {len(debt[section])} files, {sum(row["ceiling"] for row in debt[section])} comment lines')
            continue
        for row in debt[section]:
            print(f'baseline debt: {section} {json.dumps(row, ensure_ascii=False)}')
    sys.stdout.flush()
    for error in errors:
        print(error, file=sys.stderr)
    if errors:
        print(f'lint failed: {len(errors)} finding{"" if len(errors) == 1 else "s"}', file=sys.stderr)
    return 1 if errors else 0


if __name__ == '__main__':
    try:
        sys.exit(main())
    except Exception as error:
        print(f'lint input/tool failure: {error}', file=sys.stderr)
        sys.exit(2)
