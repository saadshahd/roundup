import { createRequire } from 'node:module';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { join, relative, resolve } from 'node:path';

// U8027c: a list or tree row grows with its text, so no row's height is a fixed length.
// Static reading of the App's sheets and the library's: no build, browser or test run.
const root = resolve(process.argv[2] ?? '.');

const desktop = join(root, 'apps/desktop');

const postcss = createRequire(join(desktop, 'package.json'))('postcss');

const library = join(desktop, 'node_modules/@ui-sdk/core/dist/web.css');

const LIBRARY_ROWS = ['tree-item', 'tree-label'];

const ROW_CLASS = /^(?:.*-)?row(?:-head|-button)?$|^pad-name$|^switcher-(?:item|row)$/;

const HEIGHTS = new Set(['height', 'block-size']);

const NOT_FIXED = /^(?:auto|min-content|max-content|fit-content(?:\(.*\))?|initial|unset|inherit|revert(?:-layer)?|\d+(?:\.\d+)?%)$/;

const sheets = (dir) => readdirSync(dir, { withFileTypes: true }).flatMap((entry) => {
  if (entry.name === 'node_modules') return [];

  const path = join(dir, entry.name);

  return entry.isDirectory() ? sheets(path) : entry.name.endsWith('.css') ? [path] : [];
});

const splitTop = (text, separator) => {
  const parts = [];
  let depth = 0;
  let from = 0;

  for (let at = 0; at < text.length; at += 1) {
    if ('([{'.includes(text[at])) depth += 1;
    else if (')]}'.includes(text[at])) depth -= 1;
    else if (text[at] === separator && depth === 0) { parts.push(text.slice(from, at)); from = at + 1; }
  }

  return [...parts, text.slice(from)].flatMap((part) => part.trim() === '' ? [] : [part.trim()]);
};

const specificity = (selector) => {
  const text = selector.replace(/:where\((?:[^()]|\([^()]*\))*\)/g, '');

  const inner = [...text.matchAll(/:(?:is|not|has)\(((?:[^()]|\([^()]*\))*)\)/g)].map((found) => Math.max(0, ...splitTop(found[1], ',').map(specificity)));

  const bare = text.replace(/:(?:is|not|has)\((?:[^()]|\([^()]*\))*\)/g, '');
  const ids = (bare.match(/#[\w-]+/g) ?? []).length;
  const classes = (bare.match(/\.[\w-]+|\[[^\]]*\]|:(?!:)[\w-]+/g) ?? []).length;
  const tags = (bare.replace(/\[[^\]]*\]/g, '').match(/(?:^|[\s>+~])[a-z][\w-]*/gi) ?? []).length;

  return ids * 1e6 + classes * 1e3 + tags + inner.reduce((sum, each) => sum + each, 0);
};

const subjectOf = (selector) => splitTop(selector.replace(/\s*([>+~])\s*/g, ' $1 '), ' ').filter((part) => !/^[>+~]$/.test(part)).at(-1) ?? selector;

const nest = (selector, parent) => parent === undefined ? [selector] : parent.flatMap((outer) => splitTop(selector, ',').map((inner) => inner.includes('&') ? inner.replaceAll('&', outer) : `${outer} ${inner}`));

const declarations = [];

const read = (file, layered) => {
  const walk = (node, parents, inLayer) => {
    for (const child of node.nodes ?? []) {
      if (child.type === 'atrule') walk(child, parents, inLayer || child.name === 'layer');
      else if (child.type === 'rule') {
        const selectors = splitTop(child.selector, ',').flatMap((each) => nest(each, parents));

        for (const decl of child.nodes.filter((each) => each.type === 'decl' && HEIGHTS.has(each.prop))) {
          for (const selector of selectors) declarations.push({ file, selector, prop: decl.prop, value: decl.value.trim(), layered: inLayer, order: declarations.length });
        }

        walk(child, selectors, inLayer);
      }
    }
  };

  walk(postcss.parse(readFileSync(file, 'utf8')), undefined, layered);
};

for (const file of sheets(join(desktop, 'src'))) read(file, false);

if (existsSync(library)) read(library, true);

const rank = (a, b) => Number(a.layered === false) - Number(b.layered === false) || specificity(a.selector) - specificity(b.selector) || a.order - b.order;

const rowOf = (selector) => {
  const subject = subjectOf(selector);

  return LIBRARY_ROWS.find((slot) => subject.includes(`[data-slot="${slot}"]`)) ?? (subject.match(/\.([\w-]+)/g) ?? []).map((each) => each.slice(1)).find((name) => ROW_CLASS.test(name));
};

const fixed = (decl) => !NOT_FIXED.test(decl.value);

const failures = new Set();

const byRow = new Map();

for (const decl of declarations) {
  const row = rowOf(decl.selector);

  if (row !== undefined) byRow.set(row, [...byRow.get(row) ?? [], decl]);
}

for (const [row, rules] of byRow) {
  const appRules = rules.filter((rule) => !rule.layered);

  for (const rule of LIBRARY_ROWS.includes(row) ? [rules.toSorted(rank).at(-1)] : appRules) {
    if (rule !== undefined && fixed(rule)) failures.add(`${relative(root, rule.file)}: ${rule.selector} { ${rule.prop}: ${rule.value} }`);
  }
}

if (failures.size > 0) {
  console.error(`U8027c: a row's height must be auto or a min-height Token, so its text can grow it:\n${[...failures].join('\n')}`);
  process.exit(1);
}
