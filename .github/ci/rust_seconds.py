#!/usr/bin/env python3
"""Writes `.github/ci/rust-seconds.json`, which `loop/affected.py` balances the Rust lanes by: for each test binary, the
seconds its tests keep a lane of eight test threads busy.

Usage: rust_seconds.py <folder>: the folder holds the `e14-rust*` artifacts of one full green run of `main`, as
`gh run download <run> --pattern 'e14-rust*' --dir <folder>` leaves them. A test that `.config/nextest.toml` gives more
than one thread (`threads-required`) keeps that many busy, and a test group with fewer threads than the lane fills sooner.
A binary the run lacks counts its link alone."""
from collections import Counter
import json
from pathlib import Path
import re
import sys
import tomllib
import xml.etree.ElementTree as ET

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / 'loop'))
from affected import RUST_SECONDS, alternatives  # noqa: E402

THREADS = 8
RULE = re.compile(r'package\((?P<package>[\w-]+)\)(?: & binary\((?P<binary>\w+)\))? & (?P<other>not )?test\((?:/(?P<pattern>.*)/|(?P<part>\w+))\)')


def rules(config, setting):
    """`(package, binary or None, pattern, whether the pattern names the other tests, value)` for each test with `setting`."""
    for override in config['profile']['default']['overrides']:
        if setting in override and 'platform' not in override:
            for alternative in alternatives(override['filter']):
                if not (rule := RULE.fullmatch(alternative)):
                    raise SystemExit(f'rust-seconds: cannot read the filter {alternative}')
                yield rule['package'], rule['binary'], rule['pattern'] or re.escape(rule['part']), bool(rule['other']), override[setting]


def held(binary, test, found, otherwise):
    crate, _, target = binary.partition('::')
    return next((value for package, name, pattern, other, value in found
                 if package == crate and name in (None, target) and bool(re.search(pattern, test)) != other), otherwise)


def measure(folder, config):
    wide, grouped = list(rules(config, 'threads-required')), list(rules(config, 'test-group'))
    seconds = {}
    for report in Path(folder).glob('**/junit.xml'):
        for suite in ET.parse(report).getroot().iter('testsuite'):
            binary = suite.get('name')
            used = seconds.setdefault(binary, Counter())
            for case in suite.iter('testcase'):
                threads = held(binary, case.get('name'), wide, 1)
                taken = float(case.get('time')) * (THREADS if threads == 'num-test-threads' else threads)
                used[None] += taken / THREADS
                if group := held(binary, case.get('name'), grouped, None):
                    used[group] += taken / config['test-groups'][group]['max-threads']
    return {binary: round(max(used.values(), default=0), 1) for binary, used in sorted(seconds.items())}


if __name__ == '__main__':
    found = measure(sys.argv[1], tomllib.loads((ROOT / '.config/nextest.toml').read_text()))
    if not found:
        raise SystemExit(f'rust-seconds: {sys.argv[1]} holds no junit.xml')
    (ROOT / RUST_SECONDS).write_text(json.dumps(found, indent=1) + '\n')
