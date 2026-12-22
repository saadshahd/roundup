import { parse } from '@babel/parser';
import traverseModule from '@babel/traverse';
import { createHash } from 'node:crypto';
import { posix } from 'node:path';
import { avoidedWords, languageProblems } from './grammar.mjs';
import { copyKeyTypes } from './types.mjs';
import { inventory, applyBaseline } from './baseline.mjs';

const traverse = traverseModule.default ?? traverseModule;

const defaultCatalogue = file => /(?:^|\/)copy\.ts$|(?:^|\/)sharedCopy\.ts$|^copy\/.*\.ts$/.test(file);

const production = file => /\.tsx?$/.test(file) && !/(\.test\.|Fixture|Browser|Harness|^testing\/|^perf\/|\.d\.ts$)/.test(file);

const unwrap = node => node?.type === 'TSAsExpression' || node?.type === 'TSSatisfiesExpression' ? unwrap(node.expression) : node;

const keyOf = node => node?.type === 'Identifier' ? node.name : node?.value;

const hash = text => createHash('sha256').update(text).digest('hex');

const slot = index => `⟦${index}⟧`;

const product = (left, right, merge) => left.flatMap(a => right.map(b => merge(a, b)));

// Ordered row titles and status lines longer than three words, each named exactly (U5205, U7208b, and U11246c's line in Issue #11246).
const LONG_LABELS = new Set(['Answered. The Door is told, and the Pad leaves “For you”.', 'curl -fsSL https://releases.herdr.dev/core/install.sh | sh', 'herdr-core is not installed on ⟦0⟧', 'then put herdr-core on its ssh PATH', 'Installing herdr-core on ⟦0⟧…', '⟦0⟧/⟦1⟧ ⟦2⟧ → ⟦3⟧', 'Placed in ⟦0⟧ / ⟦1⟧', "Couldn't delete ⟦0⟧ ⟦1⟧", 'Call it a day', 'What Board Agent gets', 'Open a Project first', 'Read-only: runs on GitHub CI', 'started by ⟦0⟧ (⟦1⟧)', 'Downloading ⟦value⟧ of ⟦value⟧ MB', 'Quick add from any app', '⟦0⟧ belongs to the Terminal', "can't reach ⟦0⟧: ⟦1⟧", 'Pad ⟦0⟧ was deleted', 'Find a Pad by name or Workstream', 'Changed since you read it', 'Changed since you folded it', 'Find active and recent Claude Code conversations in this Project', 'Written by ⟦0⟧ from its TLA+ check', 'Walk to the break', '⟦0⟧ more lines · ⟦1⟧ characters', '⟦0⟧ is off in ⟦1⟧', 'Restarting in ⟦0⟧ s', 'More matches: add words to narrow', 'Its Agent is gone', 'Changes since you read', 'No earlier version kept', "Couldn't show this image", 'Answer from your phone', 'Sign in QR code', 'Last seen just now', 'Signing with your GitHub key', 'Last seen ⟦value⟧ min ago', 'Last seen ⟦value⟧ h ago', 'Last seen ⟦value⟧ d ago', '⟦0⟧ waiting for its report', 'Move back from Later', '⟦0⟧ program would not stop', '⟦0⟧ programs would not stop', 'runs as ⟦0⟧ · from ⟦1⟧', 'Copy sudo kill for ⟦0⟧ from ⟦1⟧', 'Free models · no limit']);

// U5919a and U7371a and U7489c (`draft`, a pull request's state, not unfinished work) and U7675a and U7675b (the Changes view's state lines) and U7676c and U7676d (the notes bar's Sent, Couldn't send and kept-from-restart lines, in the owner's words) and U7677b and U7677d (a saved note's old-side range and the composer's save hint, in the owner's words) and U7679c (the Overview's line for a lens that lists no module, in the owner's words) and U7680a and U7680d (the Viewed count's "N of M viewed" and "All N viewed", and the words of a viewed item that changed, in the owner's words) and U8009c (the line under the Changes tabs, from the owner's draft) and U7683f (the Flows lens's "Rust not traced" line and "Changed since traced", in the owner's words) and SAC3 (the stopped Door's cause line for a Daemon restart, in the owner's words) and PU7 (the Rail menu's "Call it a day", in the owner's words) and TY2 (the toy's motion read) and PM3b (the map's Folders switch segment, in the owner's words) and PM4a (the map's Describe button, its sheet title and its prompt label, in the owner's words) and PK14 (the reopened pick line, in the scenario's words) and U52b and HM7589d (the first-run checklist's gh row, its note and the herdr-core install command, from the approved look in #9658) and TG15 (the unsent popover's Send now button and its why line, from the owner's approved draft) order these labels word for word, including their vocabulary and length.
const ORDERED_LABELS = new Set(['✓ ⟦0⟧ · earlier · click another option to change', "The engine's own default.", "The command roundup runs in a Worktree before it lands the changes on the base branch. Landing waits until it passes; empty means Landing is refused.", "Agents work on a copy of the repo and land their changes when done.", "A whole number, 1 or more.", "The Daemon restarted and ended it.", 'Daemon not responding', 'Stop the stuck Daemon and open', 'Answered. The Door is told, and the Pad leaves “For you”.', 'Cancel', "Describe this 1 folder of ⟦0⟧ in one line each, so the Project map shows what each one holds:\n\n⟦value⟧\n\nFor each folder, read its files, then write one sentence under 100 characters that says what it holds:\n- If a mod.rs, lib.rs or main.rs sits in the folder, or a <folder name>.rs beside it, make the sentence that file's first `//!` line.\n- Otherwise, if the folder has a README.md, make the sentence its first line after the title.\n- Otherwise, create a README.md in the folder holding only the sentence.\n\nChange nothing else, then land your change.", "Describe these ⟦value⟧ folders of ⟦0⟧ in one line each, so the Project map shows what each one holds:\n\n⟦value⟧\n\nFor each folder, read its files, then write one sentence under 100 characters that says what it holds:\n- If a mod.rs, lib.rs or main.rs sits in the folder, or a <folder name>.rs beside it, make the sentence that file's first `//!` line.\n- Otherwise, if the folder has a README.md, make the sentence its first line after the title.\n- Otherwise, create a README.md in the folder holding only the sentence.\n\nChange nothing else, then land your change.", 'Describe ⟦0⟧ folder', 'Describe ⟦0⟧ folders', 'Describe folders', 'Prompt for the Agent', 'One entry point and what it calls', 'Every changed folder, code and tests together', 'Code with its tests left out', 'Tests only', 'New Agent with a Prompt…', 'Jump to What Needs You', 'Open Folder…', 'Folder', 'Folders', 'Door stopped · ⟦0⟧ waiting', 'Close to the Left', 'Close to the Right', 'draft', 'No changes against ⟦0⟧', "Everything in ⟦0⟧'s folder matches ⟦1⟧", "⟦0⟧'s folder no longer exists", '⟦0⟧ updated this file', 'Sent ⟦0⟧ note to ⟦1⟧', 'Sent ⟦0⟧ notes to ⟦1⟧', "Couldn't send ⟦0⟧ note to ⟦1⟧", "Couldn't send ⟦0⟧ notes to ⟦1⟧", '⟦0⟧ note kept from before the restart', '⟦0⟧ notes kept from before the restart', 'Notes for lines no longer shown', 'Old line ⟦0⟧', 'Old lines ⟦0⟧-⟦1⟧', '⌘↵ Save · Esc Cancel', 'No changes in ⟦0⟧', '⟦0⟧ of ⟦1⟧ viewed', 'All ⟦1⟧ viewed', 'Changed since you viewed it', '⟦0⟧ not traced · ⟦1⟧ files', 'Changed since traced', 'Call it a day', '90% there by ⟦0⟧ ms, done at ⟦1⟧ ms · overshoots ⟦2⟧%', '90% there by ⟦0⟧ ms, done at ⟦1⟧ ms', 'not signed in (optional)', "PR chips and the Door's GitHub tools need it.", 'curl -fsSL https://releases.herdr.dev/core/install.sh | sh', 'Send now — I cleared it', 'Send now types a held Message once. It is for when you cleared the box but roundup saw no submit.']);

// Babel owns syntax and lexical binding resolution. This layer describes only copy policy.

export function checkCopy(files, { glossary = '', baseline = [], previous = baseline, root = '/__copy__', rules = null, catalogues = Object.keys(files).filter(defaultCatalogue) } = {}) {
  const catalogue = file => catalogues.includes(file);
  const modules = new Map();
  const keyTypes = copyKeyTypes(files, root);
  const programs = new WeakMap();
  const diagnostics = [];
  const reported = new Set();
  const occurrences = new Map();
  const used = new Set();

  const report = (rule, file, identity, text = '', branch = '') => {
    const row = { rule, identity, branch: String(branch), fingerprint: hash(text) };
    const key = JSON.stringify([file, ...Object.values(row)]);

    if (reported.has(key)) return;
    reported.add(key);
    const signature = JSON.stringify(row);
    const occurrence = (occurrences.get(signature) ?? 0) + 1;
    occurrences.set(signature, occurrence);

    if (occurrence > 1) row.identity += `#${occurrence}`;
    diagnostics.push({ ...row, file, text, message: `${file}: ${identity}${branch ? ` [${branch}]` : ''}: ${rule}${text ? `: ${text}` : ''}` });
  };

  for (const [file, source] of Object.entries(files)) {
    if (!production(file) && !catalogue(file)) continue;
    const ast = parse(source, { sourceType: 'module', plugins: ['typescript', 'jsx'] });
    const paths = new WeakMap();
    const exports = new Map();
    traverse(ast, { enter(path) { paths.set(path.node, path); }, ExportNamedDeclaration(path) {
      const declaration = path.node.declaration;

      if (declaration?.type === 'FunctionDeclaration') exports.set(declaration.id.name, declaration);

      if (declaration?.type === 'VariableDeclaration') for (const item of declaration.declarations) exports.set(item.id.name, item.init);
    } });
    const module = { file, source, ast, paths, exports };
    modules.set(file, module);
    programs.set(ast.program, module);
  }

  const resolve = (file, path) => {
    const base = posix.normalize(posix.join(posix.dirname(file), path));

    return [base, base + '.ts', base + '.tsx', base + '/index.ts'].find(candidate => modules.has(candidate));
  };

  const binding = (module, node) => module.paths.get(node)?.scope.getBinding(node.name);

  const imported = (module, bound) => {
    if (bound?.path.type !== 'ImportSpecifier') return null;
    const file = resolve(module.file, bound.path.parent.source.value);

    return file ? { module: modules.get(file), name: bound.path.node.imported.name } : null;
  };

  const entries = new Map();

  const entryMaps = new Map();

  const collect = (module, name, seen = new Set()) => {
    const exportId = `${module.file}:${name}`;

    if (entryMaps.has(exportId)) return entryMaps.get(exportId);

    if (seen.has(exportId)) throw Error(`cyclic catalogue ${exportId}`);
    const next = new Set([...seen, exportId]);
    const result = new Map();
    const object = unwrap(module.exports.get(name));

    if (object?.type !== 'ObjectExpression') {
      report('unanalysable-catalogue', module.file, name);

      return result;
    }

    for (const property of object.properties) {
      if (property.type === 'SpreadElement' && property.argument.type === 'Identifier') {
        const bound = binding(module, property.argument);
        const imp = imported(module, bound);

        if (imp) for (const [key, id] of collect(imp.module, imp.name, next)) result.set(key, id);
        else {
          const local = bound?.path.node.init;

          if (local) {
            module.exports.set(property.argument.name, local);

            for (const [key, id] of collect(module, property.argument.name, next)) result.set(key, id);
          } else report('unanalysable-catalogue', module.file, name);
        }

        continue;
      }

      if (property.type !== 'ObjectProperty' || property.computed) {
        report('unanalysable-catalogue', module.file, name);
        continue;
      }

      const key = keyOf(property.key);
      const id = `${module.file}:${key}`;
      result.set(key, id);
      entries.set(id, { module, key, node: property.value, prose: property.leadingComments?.some(c => /@prose\b/.test(c.value)) });
    }

    entryMaps.set(exportId, result);

    return result;
  };

  for (const module of modules.values()) if (catalogue(module.file)) {
    for (const name of module.exports.keys()) if (name === 'copy' || name.endsWith('Copy')) collect(module, name);
  }

  const entryId = (module, name, key) => entryMaps.get(`${module.file}:${name}`)?.get(key) ?? `${module.file}:${key}`;

  // Resolve reads via Babel bindings, including aliases and destructuring. Tests never seed reachability.
  const selections = new Map();
  const labels = new Set();

  const read = (module, parts, label = false) => {
    const [key, ...rest] = parts;
    const id = entryId(module, 'copy', key);
    used.add(id);

    if (label) labels.add(id);

    if (!selections.has(id)) selections.set(id, new Set());
    selections.get(id).add(rest.join("."));
  };

  const follow = (bound, module, prefix = [], seen = new Set(), exportName = 'copy') => {
    if (!bound || seen.has(bound)) return;
    seen.add(bound);

    const readExport = (parts, label = false) => {
      const id = entryId(module, exportName, parts[0]);
      const entry = entries.get(id);

      if (entry) read(entry.module, [entry.key, ...parts.slice(1)], label);
      else report('missing-copy', module.file, parts.join('.'));
    };

    for (const path of bound.referencePaths) {
      let current = path;
      const parts = [...prefix];
      let computed = false;
      const attribute = path.findParent(parent => parent.isJSXAttribute());
      const label = attribute ? attribute.node.name.name === 'aria-label' : Boolean(path.findParent(parent => parent.isJSXElement() && parent.node.openingElement.name.type === 'JSXIdentifier' && ['button', 'label', 'summary', 'h1', 'h2', 'h3', 'h4', 'h5', 'h6'].includes(parent.node.openingElement.name.name)));


      while (current.parentPath?.isMemberExpression() && current.parentPath.node.object === current.node) {
        const member = current.parentPath.node;
        const key = member.computed ? member.property.type === 'StringLiteral' ? member.property.value : null : member.property.name;

        if (key === null) {
          const caller = programs.get(path.findParent(parent => parent.isProgram()).node);
          const keys = rules && !rules.includes("dynamic-copy-read") ? null : keyTypes(caller.file, member.property.start, member.property.end);

          if (!keys && (!rules || rules.includes('dynamic-copy-read'))) report('dynamic-copy-read', caller.file, bound.identifier.name);

          if (!keys && rules) { parts.push('*'); break; }

          if (keys) for (const key of keys) readExport([...parts, key], label);
          computed = true;
          break;
        }

        parts.push(key);
        current = current.parentPath;
      }


      if (parts.at(-1) === 'get' && current.parentPath?.isCallExpression()) {
        parts.pop();
        const argument = current.parentPath.node.arguments[0];
        const caller = programs.get(path.findParent(parent => parent.isProgram()).node);

        const keys = argument?.type === 'StringLiteral' || argument?.type === 'NumericLiteral' ? [String(argument.value)]
          : argument ? keyTypes(caller.file, argument.start, argument.end) : null;

        if (!keys) {
          const entry = entries.get(entryId(module, exportName, parts[0]));
          const text = `${argument ? caller.source.slice(argument.start, argument.end) : ''}\n${entry ? entry.module.source.slice(entry.node.start, entry.node.end) : ''}`;
          report('dynamic-copy-read', caller.file, `${caller.file}:${parts.join('.')}`, text, '0');
          readExport([...parts, '*'], label);
        } else for (const key of keys) readExport([...parts, key], label);
        continue;
      }

      if (computed) continue;

      if (current.parentPath?.isVariableDeclarator()) {
        const id = current.parentPath.node.id;

        if (id.type === 'Identifier') follow(current.scope.getBinding(id.name), module, parts, new Set(seen), exportName);
        else if (id.type === 'ObjectPattern') for (const property of id.properties) {
          if (property.type !== 'ObjectProperty' || property.computed || property.value.type !== 'Identifier') report('dynamic-copy-read', module.file, bound.identifier.name);
          else readExport([...parts, keyOf(property.key)], label);
        }

        continue;
      }

      if (parts.length) readExport(parts, label);
      else report('dynamic-copy-read', module.file, bound.identifier.name);
    }
  };

  for (const module of modules.values()) {
    if (catalogue(module.file)) continue;
    traverse(module.ast, { ImportDeclaration(path) {
      const file = resolve(module.file, path.node.source.value);

      if (!file || !catalogue(file)) return;



      for (const specifier of path.node.specifiers) {
        if (specifier.type !== 'ImportSpecifier') { report('copy-import', module.file, path.node.source.value); continue; }

        if (!entryMaps.has(`${file}:${specifier.imported.name}`)) continue;

        follow(path.scope.getBinding(specifier.local.name), modules.get(file), [], new Set(), specifier.imported.name);
      }
    } });
  }

  const evaluating = new Set();
  const origins = new Map();
  const literals = new Map();

  // Moving a definition must not change which duplicate owns its exact exemption.
  const duplicateRank = (identity, text, branch) => {
    const index = previous.findIndex(row => row.rule === 'duplicate-copy' && row.identity === identity && row.fingerprint === hash(text) && row.branch === String(branch));

    return index < 0 ? -1 : index;
  };

  const remember = (text, module, node) => {
    const id = [...evaluating].at(-1);

    if (node.type === 'StringLiteral' && text.trim()) {
      const origin = `${module.file}:${node.start}`;

      if (!literals.has(text)) literals.set(text, new Map());
      const literal = literals.get(text).get(origin) ?? { identities: new Map() };
      literal.identities.set(entries.get(id)?.key ?? id, entries.get(id)?.module ?? module);
      literals.get(text).set(origin, literal);
    }

    if (!origins.has(id)) origins.set(id, new Map());

    if (!origins.get(id).has(text)) origins.get(id).set(text, new Set());
    origins.get(id).get(text).add(`${module.file}:${node.start}`);

    return text;
  };

  const evaluate = (module, input, env = new Map(), trail = []) => {
    const node = unwrap(input);

    if (!node) return [slot('value')];

    if (trail.includes(node)) return [slot('recursive')];
    const next = [...trail, node];
    const ev = child => evaluate(module, child, env, next);

    if (node.type === 'StringLiteral') return [remember(node.value, module, node)];

    if (node.type === 'NumericLiteral') return [String(node.value)];

    if (node.type === 'BooleanLiteral' || node.type === 'NullLiteral' || node.type === 'BinaryExpression' || node.type === 'UnaryExpression') return [slot('value')];

    if (node.type === 'Identifier') {
      if (env.has(node.name)) return env.get(node.name);
      const bound = binding(module, node);
      const imp = imported(module, bound);

      if (imp) return evaluate(imp.module, imp.module.exports.get(imp.name), env, next);

      return ev(bound?.path.node.init);
    }

    if (node.type === 'TemplateLiteral') {
      let values = [''];

      for (let i = 0; i < node.quasis.length; i++) {
        values = values.map(text => text + (node.quasis[i].value.cooked ?? ''));

        if (node.expressions[i]) values = product(values, ev(node.expressions[i]), (a, b) => a + b);

        if (values.length > 4096) throw Error('too many formatter branches');
      }

      return values.map(text => remember(text, module, node));
    }

    if (node.type === 'ConditionalExpression') return [...ev(node.consequent), ...ev(node.alternate)];

    if (node.type === 'LogicalExpression') return [...ev(node.left), ...ev(node.right)];

    if (node.type === 'ArrowFunctionExpression' || node.type === 'FunctionExpression' || node.type === 'FunctionDeclaration') {
      const params = new Map(env);
      node.params.forEach((param, index) => { const name = param.type === 'AssignmentPattern' ? param.left.name : param.type === 'RestElement' ? param.argument.name : param.name;

        if (!params.has(name)) params.set(name, [slot(index)]); });

      if (node.body.type !== 'BlockStatement') return evaluate(module, node.body, params, next);
      const returns = [];

      const visit = statement => {
        if (statement.type === 'ReturnStatement') returns.push(...evaluate(module, statement.argument, params, next));
        else if (statement.type === 'BlockStatement') statement.body.forEach(visit);
        else if (statement.type === 'IfStatement') { visit(statement.consequent);

          if (statement.alternate) visit(statement.alternate); }
      };

      node.body.body.forEach(visit);

      return returns;
    }

    if (node.type === 'ObjectExpression') {
      const id = [...evaluating].at(-1);
      const selected = selections.get(id);
      const root = unwrap(entries.get(id)?.node) === node;

      return node.properties.flatMap(property => {
        if (property.type !== 'ObjectProperty') return [];
        const key = keyOf(property.key);

        if (root && selected?.size && ![...selected].some(path => path === '' || path === '*' || path.split('.')[0] === key)) {
          report('unused-copy', module.file, `${entries.get(id).key}.${key}`, module.source.slice(property.value.start, property.value.end), '0');

          return [];
        }

        return ev(property.value);
      });
    }

    if (node.type === 'ArrayExpression') return node.elements.flatMap(ev);

    if (node.type === 'MemberExpression') {
      const bound = node.object.type === 'Identifier' ? binding(module, node.object) : null;
      const imp = imported(module, bound);
      const key = node.computed ? ['StringLiteral', 'NumericLiteral'].includes(node.property.type) ? node.property.value : null : node.property.name;

      if (!imp && bound?.identifier.name === 'copy' && key !== null) return entryValues(entryId(module, 'copy', key));

      if (imp && entryMaps.has(`${imp.module.file}:${imp.name}`) && key !== null) return entryValues(entryId(imp.module, imp.name, key));

      if (node.object.type === 'MemberExpression' && node.object.object.type === 'Identifier') {
        const outer = imported(module, binding(module, node.object.object));

        if (outer?.name === 'copy') {
          const outerKey = node.object.computed ? node.object.property.value : node.object.property.name;
          const entry = entries.get(`${outer.module.file}:${outerKey}`);
          const object = unwrap(entry?.node);

          if (object?.type === 'ObjectExpression') {
            used.add(`${outer.module.file}:${outerKey}`);

            return object.properties.flatMap(property => property.type === 'ObjectProperty' && (key === null || keyOf(property.key) === key) ? evaluate(outer.module, property.value, env, next) : []);
          }
        }
      }

      let object = unwrap(node.object.type === 'Identifier' ? bound?.path.node.init : node.object);

      if (object?.type === 'ConditionalExpression') return [object.consequent, object.alternate].flatMap(branch => ev({ ...node, object: branch }));

      if (object?.type === 'ArrayExpression' && node.computed && node.property.type === 'NumericLiteral') return ev(object.elements[node.property.value]);

      if (object?.type === 'CallExpression' && object.callee.type === 'MemberExpression' && object.callee.property.name === 'find') {
        const source = object.callee.object;
        const list = source.type === 'Identifier' ? binding(module, source)?.path.node.init : source;

        if (list?.type === 'ArrayExpression') return list.elements.flatMap(row => ev({ ...node, object: row }));
      }

      if (object?.type === 'ObjectExpression') {
        const properties = object.properties.filter(p => p.type === 'ObjectProperty' && (key === null || keyOf(p.key) === key));

        return properties.flatMap(p => ev(p.value));
      }

      return [slot('value')];
    }

    if (node.type === 'CallExpression') {
      if (node.callee.type === 'MemberExpression' && node.callee.object.type === 'Identifier') {
        const bound = binding(module, node.callee.object);
        const imp = imported(module, bound);
        const key = node.callee.computed ? node.callee.property.value : node.callee.property.name;
        const target = imp?.name === 'copy' ? imp.module : bound?.identifier.name === 'copy' ? module : null;
        const id = target ? entryId(target, imp?.name ?? 'copy', key) : null;
        const entry = entries.get(id);
        const fn = unwrap(entry?.node);

        if (fn?.type === 'ArrowFunctionExpression') {
          used.add(id);
          const params = new Map(env);
          fn.params.forEach((param, i) => params.set(param.type === 'AssignmentPattern' ? param.left.name : param.name, node.arguments[i] ? ev(node.arguments[i]) : [slot(i)]));

          return evaluate(target, fn, params, next);
        }
      }

      if (node.callee.type === 'Identifier') {
        const bound = binding(module, node.callee);
        const imp = imported(module, bound);
        const fn = unwrap(imp ? imp.module.exports.get(imp.name) : bound?.path.node.init ?? (bound?.path.isFunctionDeclaration() ? bound.path.node : null));

        if (fn?.type === 'ArrowFunctionExpression' || fn?.type === 'FunctionExpression' || fn?.type === 'FunctionDeclaration') {
          const params = new Map(env);
          fn.params.forEach((param, i) => { const name = param.type === 'AssignmentPattern' ? param.left.name : param.name; params.set(name, node.arguments[i] ? ev(node.arguments[i]) : [slot(i)]); });

          return evaluate(imp?.module ?? module, fn, params, next);
        }
      }

      if (node.callee.type === 'MemberExpression') {
        const method = keyOf(node.callee.property);

        if (method === 'toLowerCase') return ev(node.callee.object).map(value => value.toLowerCase());

        if (['trim', 'trimStart', 'trimEnd', 'toUpperCase'].includes(method)) return ev(node.callee.object).map(value => value[method]());

        if (method === 'get') {
          const bound = node.callee.object.type === 'Identifier' ? binding(module, node.callee.object) : null;
          const imp = imported(module, bound);
          const map = imp ? imp.module.exports.get(imp.name) : bound?.path.node.init;
          const mapValue = child => evaluate(imp?.module ?? module, child, env, next);
          const argument = node.arguments[0];
          const keys = argument?.type === 'StringLiteral' ? [argument.value] : argument?.type === 'Identifier' ? env.get(argument.name) : null;
          const known = keys?.every(key => !key.includes('⟦'));

          if (map?.type === 'NewExpression' && map.callee.name === 'Map') {
            const values = map.arguments[0];

            if (values?.type === 'ArrayExpression') return values.elements.flatMap(row => row?.type === 'ArrayExpression' && (!known || keys.includes(row.elements[0]?.value)) ? mapValue(row.elements[1]) : []);

            if (values?.type === 'CallExpression' && values.arguments[0]?.type === 'ObjectExpression') return values.arguments[0].properties.flatMap(property => property.type === 'ObjectProperty' && (!known || keys.includes(keyOf(property.key))) ? mapValue(property.value) : []);
          }
        }

        if (method === 'has') return [];

        if (node.callee.object.type === 'MemberExpression') return ev(node.callee.object);
      }

      if (node.callee.type === 'Identifier' && !['String', 'Number', 'Boolean'].includes(node.callee.name)) throw Error(`unanalysable call ${node.callee.name}`);

      return [slot('value')];
    }

    if (node.type === 'NewExpression' && node.callee.name === 'Map') {
      const rows = node.arguments[0];

      if (rows?.type !== 'ArrayExpression') return [slot('value')];
      const id = [...evaluating].at(-1);
      const selected = selections.get(id);
      const root = unwrap(entries.get(id)?.node) === node;

      return rows.elements.flatMap(row => {
        if (row?.type !== 'ArrayExpression') return [];
        const key = String(row.elements[0]?.value);

        if (root && selected?.size && ![...selected].some(path => path === '' || path === '*' || path === key)) {
          const value = row.elements[1];
          report('unused-copy', module.file, `${entries.get(id).key}.${key}`, module.source.slice(value.start, value.end), '0');

          return [];
        }

        return ev(row.elements[1]);
      });
    }

    throw Error(`unanalysable ${node.type}`);
  };

  const cached = new Map();

  const entryValues = id => {
    used.add(id);
    const parent = [...evaluating].at(-1);

    const inherit = values => {
      if (parent) {
        if (!origins.has(parent)) origins.set(parent, new Map());

        for (const text of values) {
          if (!origins.get(parent).has(text)) origins.get(parent).set(text, new Set());

          for (const origin of origins.get(id)?.get(text) ?? []) origins.get(parent).get(text).add(origin);
        }
      }

      return values;
    };

    if (cached.has(id)) return inherit(cached.get(id));

    if (evaluating.has(id)) throw Error('cyclic copy reference');
    const entry = entries.get(id);

    if (!entry) throw Error(`missing copy key ${id}`);
    evaluating.add(id);
    let values;

    try { values = evaluate(entry.module, entry.node); } finally { evaluating.delete(id); }

    cached.set(id, values);

    return inherit(values);
  };

  // Evaluate only reachable roots; unused entries cannot keep a dependency alive.
  for (const id of [...used]) {
    try { entryValues(id); } catch (error) { report('unanalysable-copy', entries.get(id)?.module.file ?? '', id, error.message); }
  }

  for (const [text, origins] of literals) {
    const branch = `literal:${hash(text).slice(0, 12)}`;

    const values = [...origins.values()].sort((a, b) =>
      Math.max(...[...a.identities.keys()].map(identity => duplicateRank(identity, text, branch))) - Math.max(...[...b.identities.keys()].map(identity => duplicateRank(identity, text, branch))));

    for (const { identities } of values.slice(1)) for (const [identity, module] of identities) report('duplicate-copy', module.file, identity, text, branch);
  }

  const banned = avoidedWords(glossary);
  const authored = new Map();

  for (const [id, entry] of entries) {
    const node = unwrap(entry.node);
    const reference = node.type === 'MemberExpression' && node.object.type === 'Identifier' ? imported(entry.module, binding(entry.module, node.object)) : null;

    // Forwarding a shared entry introduces neither a definition nor an unused key.
    if (reference && entryMaps.has(`${reference.module.file}:${reference.name}`)) continue;

    if (!used.has(id)) { report('unused-copy', entry.module.file, entry.key, entry.module.source.slice(entry.node.start, entry.node.end), '0'); continue; }

    const values = [...new Set(cached.get(id) ?? [])];
    const kind = !labels.has(id) && (entry.prose || values.some(text => /[.!?](?:\s|$)/.test(text))) ? 'prose' : 'label';

    for (const [branch, text] of values.entries()) {
      if (!text.trim() && entry.prose) report('unanalysable-prose', entry.module.file, entry.key, text, branch);

      if (!text.replace(/⟦[^⟧]*⟧/g, '').trim()) continue;

      if (!authored.has(text)) authored.set(text, []);
      authored.get(text).push({ id, entry, branch });

      for (const rule of (text.startsWith('roundup://') || /^⟦[^⟧]*⟧\nrup link read ⟦[^⟧]*⟧$/.test(text) ? [] : languageProblems(text, kind, banned).filter(rule => !(rule === 'label-length' && LONG_LABELS.has(text)) && !ORDERED_LABELS.has(text)))) report(rule, entry.module.file, entry.key, text, branch);
    }
  }

  for (const [text, values] of authored) {
    values.sort((a, b) => duplicateRank(a.entry.key, text, a.branch) - duplicateRank(b.entry.key, text, b.branch));
    let first;

    for (const { id, entry, branch } of values) {
      if (first && ![...(origins.get(id)?.get(text) ?? [])].some(origin => origins.get(first)?.get(text)?.has(origin))) report('duplicate-copy', entry.module.file, entry.key, text, branch);
      else first = id;
    }
  }

  return { inventory: inventory(diagnostics), diagnostics: applyBaseline(diagnostics, baseline, previous).filter(row => !rules || rules.includes(row.rule)) };
}

/** U5557b: the type checker owns chip text; this guard owns JSX's otherwise-string shortcut attribute and renderer ownership. */
export const checkKeys = files => Object.entries(files).filter(([file]) => production(file) && file !== 'keys/chords.ts').flatMap(([file, source]) => {
  const diagnostics = [];
  const fail = node => diagnostics.push({ rule: 'key-source', message: `${file}:${node.loc.start.line}: keys must come from the registry; only KeyChip emits kbd` });
  const tree = parse(source, { sourceType: 'module', plugins: ['typescript', 'jsx'] });
  const fromRegistry = node => node?.type === 'CallExpression' && node.callee.type === 'Identifier' && node.callee.name === 'ariaChord';

  const namesRegistry = (path, name, seen = new Set()) => {
    if (name === 'CHORDS') {
      if (path.isMemberExpression() && keyOf(path.node.property) === name
        && (!path.node.computed || path.get('property').isStringLiteral())) {
        const object = path.get('object');
        const binding = object.isIdentifier() ? object.scope.getBinding(object.node.name) : null;

        return binding?.path.isImportNamespaceSpecifier()
          && posix.normalize(posix.join(posix.dirname(file), binding.path.parent.source.value)).replace(/\.tsx?$/, '') === 'keys/chords';
      }

      if (path.isArrayExpression()) return path.get('elements').some(element =>
        element.isSpreadElement() && namesRegistry(element.get('argument'), name, new Set(seen)));

      if (path.isSpreadElement() || path.isTSAsExpression() || path.isTSSatisfiesExpression() || path.isTSNonNullExpression()) {
        return namesRegistry(path.get(path.isSpreadElement() ? 'argument' : 'expression'), name, seen);
      }

      // Copies and derived arrays retain their registry source regardless of the copying API.
      if (path.isCallExpression()) {
        const callee = path.get('callee');

        return (callee.isMemberExpression() && namesRegistry(callee.get('object'), name, new Set(seen)))
          || path.get('arguments').some(argument => namesRegistry(argument, name, new Set(seen)));
      }
    }

    if (!path.isIdentifier() || seen.has(path.node.name)) return false;
    seen.add(path.node.name);
    const binding = path.scope.getBinding(path.node.name);

    if (!binding) return path.node.name === name;

    if (binding.path.isImportSpecifier()) return keyOf(binding.path.node.imported) === name;

    if (binding.path.isVariableDeclarator()) return namesRegistry(binding.path.get('init'), name, seen);

    return false;
  };

  traverse(tree, {
    StringLiteral(path) {
      // Saved shortcut defaults and reservation rules belong to Settings; UI call sites cannot type physical presses.
      if (/^(?:(?:ctrl|alt|meta|shift)\+)+(?:Key[A-Z]|Digit[0-9]|[A-Z][a-zA-Z]+)$/.test(path.node.value)
        && !['settings/preferences.ts', 'settings/shortcutRules.ts', 'settings/ShortcutSetting.tsx'].includes(file)
        && !path.findParent(parent => parent.isObjectProperty() && keyOf(parent.node.key) === 'presses')) fail(path.node);
    },
    CallExpression(path) {
      const callee = path.node.callee;

      if (namesRegistry(path.get('callee'), 'shortcutLabel') && path.get('arguments.0').evaluate().confident) fail(path.node);

      if (callee.type === 'MemberExpression' && namesRegistry(path.get('callee.object'), 'CHORDS') && ['find', 'findLast', 'filter', 'findIndex', 'findLastIndex'].includes(keyOf(callee.property))) {
        const selector = path.get('arguments.0');

        // Keep selectors inline so this guard can inspect every registry lookup.
        if (!selector.isArrowFunctionExpression() && !selector.isFunctionExpression()) {
          fail(path.node);

          return;
        }

        let displayLookup = false;
        selector.traverse({
          MemberExpression(inner) { if (keyOf(inner.node.property) === 'keys') displayLookup = true; },
          ObjectProperty(inner) { if (inner.parentPath.isObjectPattern() && keyOf(inner.node.key) === 'keys') displayLookup = true; },
          CallExpression(inner) {
            const call = inner.node.callee;

            const membership = call.type === 'MemberExpression' && keyOf(call.property) === 'includes'
              && (call.object.type === 'ArrayExpression' || (call.object.type === 'MemberExpression' && keyOf(call.object.property) === 'presses'));

            if (!membership) displayLookup = true;
          },
        });

        if (displayLookup) fail(path.node);
      }
    },
    ObjectProperty(path) {
      if (keyOf(path.node.key) === 'presses') fail(path.node);

      if (keyOf(path.node.key) === 'aria-keyshortcuts' && !fromRegistry(path.node.value)) fail(path.node);
    },
    JSXOpeningElement(path) {
      if (path.node.name.name === 'kbd' && file !== 'keys/KeyChip.tsx') fail(path.node);
    },
    JSXAttribute(path) {
      if (path.node.name.name === 'aria-keyshortcuts' && !fromRegistry(path.node.value?.expression)) fail(path.node);
    },
  });

  return diagnostics;
});
