"""CI9193a: `loop/affected.py` reads the crate graph `plan` selects by from the manifests, on a machine with no cargo.

This compares that reading with cargo's own for this checkout, in a job every Rust diff starts, so a manifest
the reader misreads fails the check instead of dropping a lane."""
import importlib.util
import json
from pathlib import Path
import subprocess
import unittest

ROOT = Path(__file__).resolve().parents[2]
spec = importlib.util.spec_from_file_location('affected', ROOT / 'loop/affected.py')
affected = importlib.util.module_from_spec(spec)
spec.loader.exec_module(affected)


def shape(meta):
    """The part of `cargo metadata` the selectors read."""
    root = meta['workspace_root']
    return {package['name']: {
        'manifest': package['manifest_path'].removeprefix(root),
        'dependencies': {(dep['name'], (dep.get('kind') == 'dev') if 'kind' in dep else dep['dev']) for dep in package['dependencies']},
        'targets': {(tuple(target['kind']), target['name'], target['src_path'].removeprefix(root), target['test'],
                     tuple(target.get('required-features', []))) for target in package['targets']
                    if not {'example', 'bench', 'custom-build'} & set(target['kind'])},
    } for package in meta['packages']}


class Crates(unittest.TestCase):
    maxDiff = None

    def test_ci9193a_the_manifest_reader_agrees_with_cargo(self):
        cargo = json.loads(subprocess.run(['cargo', 'metadata', '--locked', '--format-version', '1'], cwd=ROOT, check=True,
                                          stdout=subprocess.PIPE, text=True).stdout)
        members = {package['id']: package for package in cargo['packages'] if package['id'] in cargo['workspace_members']}
        read = affected.metadata(ROOT)
        self.assertEqual(shape(read), shape({**cargo, 'packages': [*members.values()]}))
        self.assertEqual(affected.resolved_features(read), {
            members[node['id']]['name']: set(node['features']) for node in cargo['resolve']['nodes'] if node['id'] in members})


if __name__ == '__main__':
    unittest.main()
