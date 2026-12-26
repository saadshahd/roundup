"""A restored Cargo state gives the program a clean build gives, and one with another key is not unpacked."""
import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest

SCRIPT = Path(__file__).with_name('rust_state.py')
ENV = {**os.environ, 'CARGO_TARGET_DIR': 'target', 'CARGO_NET_OFFLINE': 'true'}
FILES = {
    '.gitignore': 'target\n',
    'Cargo.toml': '[package]\nname = "toy"\nversion = "0.1.0"\nedition = "2021"\n',
    'build.rs': '''fn main() {
    println!("cargo:rerun-if-changed=data");
    let mut names: Vec<_> = std::fs::read_dir("data").unwrap().map(|e| std::fs::read_to_string(e.unwrap().path()).unwrap()).collect();
    names.sort();
    println!("cargo:rustc-env=DATA={}", names.concat());
}''',
    'data/a': 'a', 'data/b': 'b', 'src/text': 'one',
    'src/part.rs': 'pub const PART: u32 = 1;',
    'src/main.rs': 'mod part; fn main() { print!("{} {} {}", part::PART, env!("DATA"), include_str!("text")) }',
}


class RustState(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root, self.repo, self.state = Path(folder.name), Path(folder.name, 'repo'), str(Path(folder.name, 'state'))
        for path, text in FILES.items():
            Path(self.repo, path).parent.mkdir(parents=True, exist_ok=True)
            Path(self.repo, path).write_text(text)
        self.home = str(self.root / 'cargo')
        Path(self.home, 'registry').mkdir(parents=True)
        self.run_in('cargo', 'generate-lockfile')
        self.run_in('git', 'init', '-q')
        self.commit()
        self.assertEqual(self.program(), '1 ab one')
        self.run_in('python3', str(SCRIPT), 'pack', self.state)

    def run_in(self, *args, **env):
        return subprocess.run(args, cwd=self.repo, env={**ENV, 'CARGO_HOME': self.home, **env}, check=True, stdout=subprocess.PIPE, text=True).stdout

    def commit(self):
        self.run_in('git', 'add', '-A')
        self.run_in('git', '-c', 'user.name=t', '-c', 'user.email=t@t', 'commit', '-qm', 'c')

    def program(self):
        self.run_in('cargo', 'build', '-q')
        return self.run_in('target/debug/toy')

    def test_each_kind_of_change_is_built(self):
        for name, edit, expected in [
            ('a module', lambda: Path(self.repo, 'src/part.rs').write_text('pub const PART: u32 = 2;'), '2 ab one'),
            ('an included file', lambda: Path(self.repo, 'src/text').write_text('two'), '2 ab two'),
            ('a file added to a folder a build script reads', lambda: Path(self.repo, 'data/c').write_text('c'), '2 abc two'),
            ('a file deleted from it', lambda: Path(self.repo, 'data/b').unlink(), '2 ac two'),
        ]:
            with self.subTest(name):
                edit()
                self.commit()
                self.run_in('git', 'clone', '-q', '.', str(self.root / 'fresh'))
                self.repo.rename(self.root / 'old')
                (self.root / 'fresh').rename(self.repo)
                self.assertIn('files differ', self.run_in('python3', str(SCRIPT), 'restore', self.state))
                self.assertEqual(self.program(), expected)
                subprocess.run(['rm', '-rf', str(self.root / 'old')], check=True)

    def test_a_macro_crate_macos_builds_is_kept(self):
        """Without it Cargo builds the macro and every crate that uses it again."""
        built = Path(self.repo, 'target/debug/deps')
        built.mkdir(exist_ok=True)
        for name in ('libmacros.dylib', 'toy.rcgu.o'):
            Path(built, name).touch(0o755)
        self.run_in('python3', str(SCRIPT), 'pack', str(self.root / 'mac'))
        packed = self.run_in('tar', '-tf', str(self.root / 'mac/state.tar.zst'), '-I', 'zstd').split()
        self.assertIn('target/debug/deps/libmacros.dylib', packed)
        self.assertNotIn('target/debug/deps/toy.rcgu.o', packed)

    def test_only_an_artifact_of_main_or_this_branch_is_fetched(self):
        """`gh` is a double: it lists the artifacts and copies the packed state on a download."""
        key = subprocess.run(['python3', '-c', 'import rust_state; print(rust_state.key())'], cwd=self.repo, check=True, text=True,
                             stdout=subprocess.PIPE, env={**ENV, 'PYTHONPATH': str(SCRIPT.parent)}).stdout.strip()
        gh = Path(self.root, 'bin/gh')
        gh.parent.mkdir()
        gh.write_text(f'''#!/bin/bash
if [ "$1" = api ]; then [[ $2 == *"name=mac-{key}&"* ]] && cat "{self.root}/artifacts.json"; else echo "$3" >"{self.root}/run"; cp -r "{self.state}" "${{@: -1}}"; fi
''')
        gh.chmod(0o755)
        for branch, repository, expired, fetched in [
            ('main', 1, False, True), ('mine', 1, False, True), ('other', 1, False, False), ('main', 2, False, False), ('main', 1, True, False),
        ]:
            with self.subTest(branch=branch, repository=repository, expired=expired):
                Path(self.root, 'artifacts.json').write_text(json.dumps({'artifacts': [{
                    'expired': expired, 'created_at': '2026-01-01',
                    'workflow_run': {'id': 7, 'head_branch': branch, 'head_repository_id': repository, 'repository_id': 1}}]}))
                folder = tempfile.mkdtemp(dir=self.root) + '/state'
                told = self.run_in('python3', str(SCRIPT), 'fetch', 'mac', folder, PATH=f'{gh.parent}:{os.environ["PATH"]}',
                                   GITHUB_REPOSITORY='o/r', GITHUB_REF_NAME='mine')
                self.assertEqual(Path(folder, 'restored').exists(), fetched, told)

    def test_a_state_with_another_key_is_not_unpacked(self):
        self.run_in('rm', '-rf', 'target')
        self.assertIn('starts cold', self.run_in('python3', str(SCRIPT), 'restore', self.state, RUSTFLAGS='-Copt-level=1'))
        self.assertFalse(Path(self.repo, 'target').exists())


if __name__ == '__main__':
    unittest.main()
