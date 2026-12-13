"""T9440a: every comment is debt. ast-grep parses them; a file's ceiling is the number of lines its comments sit on."""
import json
from pathlib import Path
import re

LANGUAGES = {'.rs': 'Rust', '.ts': 'TypeScript', '.tsx': 'Tsx', '.js': 'JavaScript', '.mjs': 'JavaScript', '.py': 'Python', '.sh': 'Bash', '.css': 'Css', '.yml': 'Yaml', '.yaml': 'Yaml'}
RULES = {'Rust': {'any': [{'kind': 'line_comment'}, {'kind': 'block_comment'}]}}
LINE_LEADERS = {'.toml': '#', '.just': '#', '.sql': '--'}
LINE_DIRECTIVES = (r'#!', r'#:schema\b')
EXEMPT = ('vendor/', 'spikes/', 'patches/', 'packages/contracts/generated/')
NESTED = ('crates', 'apps', 'extensions', 'tools', '.claude', '.github', '.agents')
CARRIES = r'//\s*(SAFETY|listener-owner):\s*\S'
SCRIPT = [r'//\s*(@ts-(expect-error|ignore|nocheck|check)|eslint-(disable|enable)|oxlint-(disable|enable)|biome-ignore|prettier-ignore)\b',
          r'///\s*<reference\b', r'//\s*(@jsx\w*|@vitest-environment)\b',
          r'/\*+\s*(eslint-(disable|enable)|oxlint-(disable|enable)|@refresh|@jsx\w*|@vite-ignore|@vitest-environment|@prose|webpackIgnore|c8 ignore|istanbul ignore|v8 ignore)\b', CARRIES]
DIRECTIVES = {
    'Rust': [CARRIES],
    'TypeScript': SCRIPT, 'Tsx': SCRIPT, 'JavaScript': SCRIPT,
    'Python': [r'#\s*(noqa|type:|pyright:|pragma:|fmt:|ruff:|mypy:|pylint:|isort:|-\*-)'],
    'Bash': [r'#\s*(shellcheck|shfmt)\b'],
    'Css': [r'/\*\s*(stylelint-(disable|enable)|prettier-ignore)\b'],
    'Yaml': [r'#\s*(yaml-language-server|yamllint)\b'],
}
DOC = re.compile(r'(///(?!/)|//!|/\*\*(?![*/])|/\*!)')


def leader(path):
    """The whole-line comment marker of a toml, justfile or non-migration sql file; sqlx checksums migrations, so editing one breaks databases."""
    name = Path(path).name
    if name == 'justfile':
        return '#'
    if Path(path).suffix == '.sql' and 'migrations' in path.split('/')[:-1]:
        return None
    return LINE_LEADERS.get(Path(path).suffix)


def sources(paths, root, attrs, is_generated):
    """Tracked files of a covered language, by language; the line-scanned ones under `line`."""
    result = {}
    for path in paths:
        language = LANGUAGES.get(Path(path).suffix) or ('line' if leader(path) else None)
        file = root / path
        if language and not path.startswith(EXEMPT) and file.is_file() and not file.is_symlink() and not is_generated(root, path, file.read_bytes(), attrs):
            result.setdefault(language, []).append(path)
    return result


def parse(root, run, ast_grep, language, paths):
    rule = json.dumps({'id': 'comment', 'language': language, 'message': 'comment', 'severity': 'error', 'rule': RULES.get(language, {'kind': 'comment'})})
    for start in range(0, len(paths), 150):
        output = run([ast_grep, 'scan', '--inline-rules', rule, '--json=compact', '--no-ignore=hidden', '--no-ignore=dot', '--no-ignore=exclude', '--no-ignore=global', '--no-ignore=parent', '--no-ignore=vcs', '--', *paths[start:start + 150]], root, (0, 1))
        yield from json.loads(output.stdout)


def scan_lines(file, marker):
    """A file's bytes and its whole-line comments, as `spans` yields them. Trailing comments are not counted: telling them from a `#` or `--` inside a string takes a parser."""
    raw = file.read_bytes()
    comments = []
    begin = 0
    for number, line in enumerate(raw.decode(errors='replace').split('\n')):
        text = line.strip()
        if text.startswith(marker) and not any(re.match(pattern, text) for pattern in LINE_DIRECTIVES):
            comments.append((number, number, 'plain', text, begin + len(line.encode()) - len(line.lstrip().encode())))
        begin += len(line.encode()) + 1
    return raw, comments


def spans(root, run, ast_grep, paths, attrs, is_generated):
    """Per covered file: its bytes and each comment no tool reads, as (first line, last line, kind, text, byte offset), `kind` doc or plain. A SAFETY or listener-owner reason runs on over the `//` lines directly below it."""
    for language, group in sources(paths, root, attrs, is_generated).items():
        if language == 'line':
            for path in group:
                yield path, *scan_lines(root / path, leader(path))
            continue
        found = {}
        for match in parse(root, run, ast_grep, language, group):
            found.setdefault(match['file'], []).append(match)
        for path in group:
            raw = (root / path).read_bytes()
            comments = []
            carried = -2
            for match in sorted(found.get(path, []), key=lambda match: match['range']['byteOffset']['start']):
                text = match['text'].rstrip('\n')
                begin = match['range']['byteOffset']['start']
                first = match['range']['start']['line']
                continued = first == carried + 1 and text.startswith('//') and not raw[:begin].rsplit(b'\n', 1)[-1].strip()
                if continued or re.match(CARRIES, text):
                    carried = first + text.count('\n')
                if not (continued or (begin == 0 and raw.startswith(b'#!')) or any(re.match(pattern, text) for pattern in DIRECTIVES[language])):
                    comments.append((first, first + text.count('\n'), 'doc' if DOC.match(text) else 'plain', text, begin))
            yield path, raw, comments


def listing(root, run, ast_grep, paths, attrs, is_generated, folder):
    """Every comment under a folder: `path:line: first line of text`."""
    prefix = folder.rstrip('/') + '/'
    return [f'{path}:{first + 1}: {text.splitlines()[0]}' for path, _, comments in spans(root, run, ast_grep, [p for p in paths if p.startswith(prefix)], attrs, is_generated) for first, _, _, text, _ in comments]


def measure(root, run, ast_grep, paths, attrs, is_generated):
    """Per file: its source lines and, per kind (doc or plain), the lines its comments sit on, split into comment-only and code-plus-comment."""
    result = {}
    for path, raw, comments in spans(root, run, ast_grep, paths, attrs, is_generated):
        masked = bytearray(raw)
        for _, _, _, text, begin in comments:
            for index in range(begin, begin + len(text.encode())):
                if masked[index] != 0x0A:
                    masked[index] = 0x20
        code = masked.split(b'\n')
        counts = {(kind, whole): set() for kind in ('doc', 'plain') for whole in (True, False)}
        for first, last, kind, *_ in comments:
            for line in range(first, last + 1):
                counts[(kind, not code[line].strip())].add(line)
        result[path] = {'source': raw.count(b'\n') + (not raw.endswith(b'\n') and bool(raw)), **{key: len(lines) for key, lines in counts.items()}}
    return result


def inventory(root, run, ast_grep, paths, attrs, is_generated):
    rows = measure(root, run, ast_grep, paths, attrs, is_generated)
    return [{'path': path, 'ceiling': total} for path, row in sorted(rows.items()) if (total := sum(value for key, value in row.items() if key != 'source'))]


def module(path):
    parts = path.split('/')
    return '/'.join(parts[:2]) if parts[0] in NESTED and len(parts) > 2 else parts[0] if len(parts) > 1 else '(root)'


def table(rows):
    """The estimate: comment lines by kind and module folder, and the lines deleting them sheds."""
    by_module = {}
    for path, row in rows.items():
        total = by_module.setdefault(module(path), dict.fromkeys(('source', 'doc', 'plain', 'shed', 'trailing'), 0))
        total['source'] += row['source']
        for kind in ('doc', 'plain'):
            total[kind] += row[(kind, True)] + row[(kind, False)]
            total['shed'] += row[(kind, True)]
            total['trailing'] += row[(kind, False)]
    by_module['total'] = {key: sum(total[key] for total in by_module.values()) for key in ('source', 'doc', 'plain', 'shed', 'trailing')}
    lines = ['| Module folder | Source lines | Doc comment lines | Other comment lines | Lines shed | Code with trailing comment | Share shed |', '| --- | ---: | ---: | ---: | ---: | ---: | ---: |']
    for name, total in sorted(by_module.items(), key=lambda item: (item[0] == 'total', -item[1]['shed'])):
        if total['shed'] or total['trailing']:
            lines.append(f'| {name} | {total["source"]} | {total["doc"]} | {total["plain"]} | {total["shed"]} | {total["trailing"]} | {total["shed"] / total["source"]:.1%} |')
    return '\n'.join(lines)
