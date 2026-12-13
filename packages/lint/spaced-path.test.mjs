import { test } from 'node:test';
import assert from 'node:assert/strict';
import { copyFileSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { spawnSync } from 'node:child_process';

const here = dirname(fileURLToPath(import.meta.url));

const repo = resolve(here, '../..');

const exitsIn = (name) => {
  const base = mkdtempSync(join(tmpdir(), 'lint-space-'));

  try {
    const dir = join(base, name);
    const root = join(dir, 'checkout');
    mkdirSync(join(root, 'apps/desktop/src'), { recursive: true });
    writeFileSync(join(root, 'apps/desktop/package.json'), '{}');
    writeFileSync(join(root, 'apps/desktop/src/a.css'), '.a { color: red; }');
    mkdirSync(join(dir, 'lint'));
    symlinkSync(join(here, 'node_modules'), join(dir, 'lint/node_modules'));
    symlinkSync(join(repo, 'apps/desktop/node_modules'), join(root, 'apps/desktop/node_modules'));
    copyFileSync(join(here, 'lazy-sheets.json'), join(dir, 'lint/lazy-sheets.json'));

    return ['cycles.mjs', 'eager-sheets.mjs', 'row-heights.mjs'].map((script) => {
      copyFileSync(join(here, script), join(dir, 'lint', script));

      return spawnSync(process.execPath, [join(dir, 'lint', script), root], { encoding: 'utf8', timeout: 20000 }).status;
    });
  } finally {
    rmSync(base, { recursive: true, force: true });
  }
};

test('ws9812a_paths_with_spaces', () => {
  assert.deepEqual(exitsIn('with space'), exitsIn('without'));
});

test('ws9812a_no_url_pathname_from_import_meta_url', () => {
  const offenders = [];

  const walk = (dir) => {
    for (const entry of readdirSync(dir, { withFileTypes: true })) {
      if (entry.name === 'node_modules') continue;
      const path = join(dir, entry.name);

      if (entry.isDirectory()) walk(path);
      else if (/\.(mjs|ts|tsx)$/.test(entry.name) && !path.endsWith('spaced-path.test.mjs') && /new URL\([^)]*import\.meta\.url\)\.pathname/.test(readFileSync(path, 'utf8'))) offenders.push(path);
    }
  };

  for (const root of ['tools', 'packages']) walk(join(repo, root));

  for (const ext of readdirSync(join(repo, 'extensions'))) for (const sub of ['src', 'test']) { try { walk(join(repo, 'extensions', ext, sub)); } catch {} }

  assert.deepEqual(offenders, []);
});
