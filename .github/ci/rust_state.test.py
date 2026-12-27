"""A restored Cargo state gives the program a clean build gives, and one with another key is not used."""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

SCRIPT = Path(__file__).with_name('rust_state.py')
ENV = {**os.environ, 'CARGO_TARGET_DIR': 'target', 'CARGO_NET_OFFLINE': 'true'}
SUDO = ['sudo'] if os.geteuid() else []
FILES = {
    '.gitignore': 'target\n',
    'rust-toolchain.toml': Path(__file__).parents[2].joinpath('rust-toolchain.toml').read_text(),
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
        self.root = Path(tempfile.mkdtemp())
        self.repo = self.root / 'repo'
        self.addCleanup(subprocess.run, [*SUDO, 'rm', '-rf', self.root], check=True)
        for path, text in FILES.items():
            Path(self.repo, path).parent.mkdir(parents=True, exist_ok=True)
            Path(self.repo, path).write_text(text)
        self.home = str(self.root / 'cargo')
        Path(self.home, 'registry').mkdir(parents=True)
        self.run_in('cargo', 'generate-lockfile')
        self.run_in('git', 'init', '-q')
        self.commit()
        self.assertEqual(self.program(), '1 ab one')
        self.run_in('python3', str(SCRIPT), 'pack', 'mac', str(self.root / 'packed'))
        [self.image] = self.root.glob('packed/mac-*')
        self.restored = 0

    def run_in(self, *args, **env):
        return subprocess.run(args, cwd=self.repo, env={**ENV, 'CARGO_HOME': self.home, **env}, check=True, stdout=subprocess.PIPE, text=True).stdout

    def restore(self, **env):
        self.restored += 1
        folder = self.root / f'restored{self.restored}'
        self.addCleanup(self.unmount)
        return folder, self.run_in('python3', str(SCRIPT), 'restore', str(self.image), str(folder), **env)

    def unmount(self):
        if sys.platform == 'darwin':
            for path in self.root.glob('**/image'):
                if path.is_mount():
                    subprocess.run(['hdiutil', 'detach', '-force', '-quiet', path], check=True)
            return
        mounts = [line.split()[1] for line in Path('/proc/mounts').read_text().splitlines() if line.split()[1].startswith(f'{self.root}/')]
        for path in reversed(mounts):
            subprocess.run([*SUDO, 'umount', path], check=True)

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
                self.unmount()
                self.repo.rename(self.root / 'old')
                (self.root / 'fresh').rename(self.repo)
                self.assertIn('files differ', self.restore()[1])
                self.assertEqual(self.program(), expected)
                subprocess.run(['rm', '-rf', str(self.root / 'old')], check=True)

    def test_what_did_not_change_is_not_built_again(self):
        built = lambda: int(Path(self.repo, 'target/debug/toy').stat().st_mtime)
        before = built()
        self.restore()
        self.assertEqual(self.program(), '1 ab one')
        self.assertEqual(built(), before)

    def test_only_an_artifact_of_main_or_this_branch_is_fetched(self):
        """`gh`, `curl` and `aria2c` are doubles: one lists the artifacts, the others give an address and the image."""
        doubles = self.root / 'bin'
        doubles.mkdir()
        for name, does in {'gh': f'[[ $2 == *"name={self.image.name}&"* ]] && cat "{self.root}/artifacts.json"', 'curl': f'[[ $* == *redirect_url* ]] && echo address || cat "{self.image}"',
                           'aria2c': f'while [ "$1" != -d ]; do shift; done; mkdir -p "$2"; cp "{self.image}" "$2/$4"'}.items():
            Path(doubles, name).write_text(f'#!/bin/bash\n{does}\n')
            Path(doubles, name).chmod(0o755)
        for branch, repository, expired, fetched in [
            ('main', 1, False, True), ('mine', 1, False, True), ('other', 1, False, False), ('main', 2, False, False), ('main', 1, True, False),
        ]:
            with self.subTest(branch=branch, repository=repository, expired=expired):
                self.addCleanup(self.unmount)
                Path(self.root, 'artifacts.json').write_text(json.dumps({'artifacts': [{
                    'expired': expired, 'created_at': '2026-01-01T00:00:00Z', 'archive_download_url': 'https://api',
                    'workflow_run': {'id': 7, 'head_branch': branch, 'head_repository_id': repository, 'repository_id': 1}}]}))
                folder = tempfile.mkdtemp(dir=self.root) + '/state'
                told = self.run_in('python3', str(SCRIPT), 'fetch', 'mac', folder, PATH=f'{doubles}:{os.environ["PATH"]}',
                                   GITHUB_REPOSITORY='o/r', GITHUB_REF_NAME='mine', GH_TOKEN='t')
                self.assertEqual(Path(folder, 'restored').exists(), fetched, told)
                self.unmount()

    def test_a_state_with_another_key_is_not_used(self):
        self.run_in('rm', '-rf', 'target')
        folder, told = self.restore(RUSTFLAGS='-Copt-level=1')
        self.assertIn('starts cold', told)
        self.assertFalse(Path(folder, 'restored').exists() or Path(self.repo, 'target').exists())


if __name__ == '__main__':
    unittest.main()
