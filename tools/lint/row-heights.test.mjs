import { fileURLToPath } from 'node:url';
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { mkdtempSync, mkdirSync, writeFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, dirname } from 'node:path';
import { spawnSync } from 'node:child_process';

const run = (app, library = '') => {
  const root = mkdtempSync(join(tmpdir(), 'lint-rows-'));

  try {
    for (const [path, source] of Object.entries({ 'apps/desktop/src/a.css': app, 'apps/desktop/node_modules/@ui-sdk/core/dist/web.css': library })) {
      mkdirSync(dirname(join(root, path)), { recursive: true });
      writeFileSync(join(root, path), source);
    }

    // The sheets resolve postcss from the real desktop package.
    writeFileSync(join(root, 'apps/desktop/package.json'), '{}');

    return spawnSync(process.execPath, [fileURLToPath(new URL('./row-heights.mjs', import.meta.url)), root], { encoding: 'utf8', timeout: 10000, env: { ...process.env, NODE_PATH: join(process.cwd(), '../../apps/desktop/node_modules') } });
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
};

const LIBRARY = '@layer ui-sdk { [data-slot="tree-label"] { height: calc(var(--ui-spacing) * 7.5); } }';

test('u8027c_the_lint_fails_a_row_with_a_fixed_height_and_passes_auto_and_min_height', () => {
  const fixed = run('.todo-row { height: var(--space-5); }');

  assert.equal(fixed.status, 1);
  assert.match(fixed.stderr, /\.todo-row/);
  assert.equal(run('.todo-row { block-size: 2rem; }').status, 1);
  assert.equal(run('.todo-row { height: auto; min-height: var(--space-5); }').status, 0);
  assert.equal(run('.todo-row { min-block-size: var(--space-5); }').status, 0);
  assert.equal(run('.todo-row-mark { height: var(--space-3); }').status, 0);
});

test('u8027c_the_library_fixed_label_height_fails_until_an_app_rule_beats_it', () => {
  const lost = run('.app-tree { gap: 0; }', LIBRARY);

  assert.equal(lost.status, 1);
  assert.match(lost.stderr, /tree-label/);
  assert.equal(run('.app-tree [data-slot="tree-label"] { height: auto; }', LIBRARY).status, 0);
});
