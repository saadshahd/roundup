import { copy } from "./app/copy";
import { cleanup, fireEvent, screen, waitFor } from "@solidjs/testing-library";
import { flush } from "solid-js";
import { afterEach, expect, it } from "vitest";
import { RpcError } from "./app/seam";
import { door, workstream } from "./testing/nodes";
import { mountRailAndPane } from "./terminal/paneHarness";
import { notices } from "./testing/notices";

afterEach(cleanup);

import { parse } from "@babel/parser";
import { isNode } from "@babel/types";
import type { Node } from "@babel/types";
import { existsSync, readFileSync, readdirSync } from "node:fs";
import { dirname, join, posix } from "node:path";

const ROOT = join(process.cwd(), "src");

const files = () =>
  readdirSync(ROOT, { recursive: true, encoding: "utf8" }).filter((file) =>
    /\.tsx?$/.test(file),
  );

const catalogue = (file: string) =>
  /(?:^|\/)copy\.ts$|^sharedCopy\.ts$/.test(file);

const production = (file: string) =>
  !/(\.test\.|Fixture|Browser|Harness|^testing\/|^perf\/|\.d\.ts$)/.test(file);

const sources = () =>
  files().filter((file) => production(file) && !catalogue(file));

const owner = (file: string) =>
  file.includes("/") ? file.split("/")[0]! : "app";

it("u471_copy_modules_belong_to_their_surfaces", () => {
  expect(existsSync(join(ROOT, "copy.ts"))).toBe(false);
  const modules = files().filter(catalogue);
  expect(modules.filter((file) => file === "sharedCopy.ts")).toHaveLength(1);
  const sharedUses = new Map<string, Set<string>>();

  for (const file of files().filter(
    (file) => production(file) || catalogue(file),
  )) {
    const source = readFileSync(join(ROOT, file), "utf8");

    if (catalogue(file))
      expect(source.split("\n").length, file).toBeLessThanOrEqual(1000);
    visit(
      parse(source, { sourceType: "module", plugins: ["typescript", "jsx"] }),
      [],
      (node) => {
        if (node.type !== "ImportDeclaration") return;

        const target =
          posix.normalize(join(dirname(file), node.source.value)) + ".ts";

        if (file === "sharedCopy.ts")
          expect(node.importKind, node.source.value).toBe("type");

        // A package module (an icon named copy) is no surface's catalogue.
        if (!node.source.value.startsWith(".")) return;

        if (!catalogue(target)) return;

        if (target === "sharedCopy.ts") {
          expect(catalogue(file), file).toBe(true);

          return;
        }

        expect(target, file).toBe(`${owner(file)}/copy.ts`);
      },
    );

    if (!catalogue(file) || file === "sharedCopy.ts") continue;
    visit(
      parse(source, { sourceType: "module", plugins: ["typescript"] }),
      [],
      (node, ancestors) => {
        if (
          node.type === "SpreadElement" &&
          ancestors.at(-1)?.type === "ObjectExpression"
        )
          throw new Error(`${file}: catalogue spreads hide ownership`);

        if (
          node.type === "MemberExpression" &&
          node.object.type === "Identifier" &&
          node.object.name === "sharedCopy" &&
          node.property.type === "Identifier"
        ) {
          const users = sharedUses.get(node.property.name) ?? new Set<string>();
          users.add(owner(file));
          sharedUses.set(node.property.name, users);
        }
      },
    );
  }

  const sharedKeys: string[] = [];
  visit(
    parse(readFileSync(join(ROOT, "sharedCopy.ts"), "utf8"), {
      sourceType: "module",
      plugins: ["typescript"],
    }),
    [],
    (node) => {
      if (
        node.type !== "VariableDeclarator" ||
        node.id.type !== "Identifier" ||
        node.id.name !== "copy" ||
        node.init?.type !== "TSAsExpression" ||
        node.init.expression.type !== "ObjectExpression"
      )
        return;

      for (const property of node.init.expression.properties)
        if (
          property.type === "ObjectProperty" &&
          property.key.type === "Identifier"
        )
          sharedKeys.push(property.key.name);
    },
  );
  expect([...sharedUses.keys()].sort()).toEqual(sharedKeys.sort());

  for (const [key, users] of sharedUses)
    expect(users.size, key).toBeGreaterThan(1);
});

const visit = (
  node: Node,
  ancestors: readonly Node[],
  read: (node: Node, ancestors: readonly Node[]) => void,
) => {
  read(node, ancestors);

  for (const child of Object.values(node)) {
    if (isNode(child)) visit(child, [...ancestors, node], read);
    else if (Array.isArray(child))
      for (const each of child)
        if (isNode(each)) visit(each, [...ancestors, node], read);
  }
};

// These are executable structure or diagnostics never shown by the App, not copy exemptions.
const STRUCTURE = new Set([
  // The key registry layer discriminant selects an executable scope, never a label.
  "layer",
  // U3794: tool names the Agent runtime sends and a selector for text fields are executable structure, not prose.
  "Bash",
  "REPL",
  "Edit",
  "MultiEdit",
  "Write",
  "NotebookEdit",
  "textarea, select, [contenteditable]:not([contenteditable=false]), input:not([type=radio]):not([type=checkbox]):not([type=button])",
  // ELK layout option values, SVG path data and a class name for the statechart Pad and the panel statechart, never shown.
  "DOWN",
  "RIGHT",
  "POLYLINE",
  "SPLINES",
  "ORTHOGONAL",
  "NODES_AND_EDGES",
  "M  ",
  "L ",
  "L",
  "C ",
  "statechart-rule is- ",
  // U3517a: a console-only font fallback diagnostic, never rendered by the App.
  "Terminal font unavailable; using the fallback face",
  // U8069b: a console-only refusal diagnostic, never rendered by the App.
  " : missing terminal id",
  // U2749b: a development/test invariant, never App copy.
  "Tooltip anchor excludes its opening pointer",
  // U3309: physical key codes (including the generated Digit template) never render as copy.
  "ArrowUp",
  "ArrowDown",
  "ArrowLeft",
  "ArrowRight",
  "Digit ",
  // U2239/U3721–U3724: registry key names and physical codes are executable structure, not prose.
  "N",
  "KeyN",
  "R",
  "KeyR",
  "D",
  "E",
  "O",
  "A",
  "X",
  "C",
  "Tab",
  "J K",
  "P",
  "KeyP",
  "KeyA",
  "KeyX",
  "KeyC",
  "shift+Tab",
  "Esc",
  "Escape",
  "Enter",
  "KeyD",
  "KeyE",
  "KeyO",
  "J",
  "⇧J",
  "K",
  "M",
  "W",
  "B",
  "T",
  "I",
  "U",
  "KeyI",
  "KeyJ",
  "KeyK",
  "KeyM",
  "KeyW",
  "KeyB",
  "KeyU",
  "KeyT",
  "Shift+KeyJ",
  "Shift",
  "Control",
  "Alt",
  "Meta",
  "CapsLock",
  // Solid 2 and ui-sdk wiring: DOM event names, key names, ARIA token values, CSS shorthand, ui-sdk part names, an id prefix, the Rail row's class and developer invariants are never shown.
  "blur",
  "F2",
  "Home",
  "End",
  "true",
  "false",
  "treeitem",
  "a:",
  "root",
  "div",
  "side",
  "rest",
  "1 / 1 / auto / auto",
  "rail-row row-wash",
  "rail-row row-wash rail-root-divider",
  "no item parent at depth   for  ",
  "A Dialog's content renders inside its Root.",
  "A Panel's content renders inside its Root.",
  "Popover parts belong inside Popover.Root",
  "A ui-sdk primitive declares no options",
  "index.html has no #root element",
  "the keystroke run needs a Project open",
  "RpcError",
  "(prefers-reduced-motion: reduce)",
  "(prefers-color-scheme: dark)",
  // U3529: display media and a recovery availability discriminant, never displayed copy.
  "(prefers-contrast: more)",
  "(forced-colors: active)",
  "unavailable",
  "input, textarea, [contenteditable]",
  'input, textarea, [contenteditable="true"]',
  'input, textarea, select, [contenteditable="true"]',
  "select, input, button",
  "input, textarea, select, [contenteditable], .todo-blocker",
  "visual-source is-open",
  'ui-monospace, "SF Mono", Menlo, monospace',
  "no open Project: a region read the ConnectedProject outside one",
  "no toast region: a view showed a message outside the App's Toast queue",
  "the Rail's indent step has no width",
  "  last: ",
  "  open todos: ",
  "  pads: ",
]);

const UI_ATTRIBUTES =
  /^(aria-label|aria-description|aria-valuetext|title|placeholder|alt|label|fallback)$/;

// A value only compared (`a === "x"`, a conditional's test) picks what shows; the App never shows the value itself.
const COMPARISONS = new Set([
  "===",
  "!==",
  "==",
  "!=",
  "<",
  "<=",
  ">",
  ">=",
  "in",
  "instanceof",
]);

const compared = (inner: readonly Node[], node: Node) =>
  [...inner, node].some(
    (each, at, path) =>
      (each.type === "BinaryExpression" && COMPARISONS.has(each.operator)) ||
      (each.type === "ConditionalExpression" && each.test === path[at + 1]),
  );

const candidates = (source: string): { line: number; text: string }[] => {
  const found: { line: number; text: string }[] = [];

  const tree = parse(source, {
    sourceType: "module",
    plugins: ["typescript", "jsx"],
  });

  const bindings = new Map<string, Node>();
  const used = new Set<string>();

  visit(tree, [], (node, ancestors) => {
    if (
      node.type === "VariableDeclarator" &&
      node.id.type === "Identifier" &&
      node.init
    )
      bindings.set(node.id.name, node.init);

    if (
      node.type === "CallExpression" &&
      node.callee.type === "MemberExpression" &&
      node.callee.property.type === "Identifier" &&
      node.callee.property.name === "setAttribute" &&
      node.arguments[0]?.type === "StringLiteral" &&
      UI_ATTRIBUTES.test(node.arguments[0].value)
    ) {
      const value = node.arguments[1];

      if (value && isNode(value))
        visit(value, [], (each) => {
          if (each.type === "Identifier") used.add(each.name);
        });
    }

    if (node.type !== "JSXExpressionContainer") return;

    const parent = ancestors.at(-1);

    if (
      parent?.type === "JSXAttribute" &&
      (parent.name.type !== "JSXIdentifier" ||
        !UI_ATTRIBUTES.test(parent.name.name))
    )
      return;

    // A UI attribute's JSX value (a `fallback` element) shows only its own text and UI attributes, never its other props.
    const shown = (inner: readonly Node[]) =>
      !inner.some(
        (each) =>
          each.type === "JSXAttribute" &&
          (each.name.type !== "JSXIdentifier" ||
            !UI_ATTRIBUTES.test(each.name.name)),
      );

    visit(node.expression, [], (each, inner) => {
      if (each.type === "Identifier" && shown(inner) && !compared(inner, each))
        used.add(each.name);
    });
  });

  for (const name of used) {
    const bound = bindings.get(name);

    if (
      bound &&
      ![
        "ArrowFunctionExpression",
        "FunctionExpression",
        "CallExpression",
      ].includes(bound.type)
    )
      visit(bound, [], (each, inner) => {
        if (each.type === "Identifier" && !compared(inner, each))
          used.add(each.name);
      });
  }

  visit(tree, [], (node, ancestors) => {
    if (
      ancestors.some(
        (each) =>
          (each.type.startsWith("TS") &&
            each.type !== "TSAsExpression" &&
            each.type !== "TSSatisfiesExpression") ||
          each.type === "ImportDeclaration",
      )
    )
      return;

    if (
      ancestors.some(
        (each) =>
          each.type === "TemplateLiteral" &&
          /^<a href=/.test(each.quasis[0]?.value.cooked ?? ""),
      )
    )
      return;

    // Pad Markdown wrappers and the For Agents fold (U7312a) are markup delimiters; their contents remain expressions checked below.
    if (
      node.type === "TemplateLiteral" &&
      /^(?:<span data-pad-color=" "> <\/span>|<mark> <\/mark>|<details data-pad-agents><summary> <\/summary> <\/details>)$/.test(
        node.quasis.map((part) => part.value.cooked ?? "").join(" "),
      )
    )
      return;
    const parent = ancestors.at(-1);

    // FontFaceSet.load consumes CSS font syntax, never App copy.
    const call =
      (parent?.type === "CallExpression" ||
        parent?.type === "OptionalCallExpression") &&
      (parent.callee.type === "MemberExpression" ||
        parent.callee.type === "OptionalMemberExpression")
        ? parent.callee
        : null;

    const owner = call?.object;

    if (
      call?.property.type === "Identifier" &&
      call.property.name === "load" &&
      owner?.type === "MemberExpression" &&
      owner.object.type === "Identifier" &&
      owner.object.name === "document" &&
      owner.property.type === "Identifier" &&
      owner.property.name === "fonts"
    )
      return;

    const uiSetter =
      (parent?.type === "CallExpression" ||
        parent?.type === "OptionalCallExpression") &&
      call?.property.type === "Identifier" &&
      call.property.name === "setAttribute" &&
      parent.arguments[0]?.type === "StringLiteral" &&
      UI_ATTRIBUTES.test(parent.arguments[0].value) &&
      parent.arguments[1] === node;

    if (
      !uiSetter &&
      call?.property.type === "Identifier" &&
      [
        "rpc",
        "setAttribute",
        "getAttribute",
        "querySelector",
        "querySelectorAll",
        "closest",
        "split",
        "scrollIntoView",
        "hasAttribute",
      ].includes(call.property.name)
    )
      return;

    if (
      parent?.type === "ReturnStatement" &&
      ancestors.some(
        (each) =>
          each.type === "VariableDeclarator" &&
          each.id.type === "Identifier" &&
          ["placeOf", "createDoorMode"].includes(each.id.name),
      )
    )
      return;

    if (
      parent?.type === "BinaryExpression" &&
      ["===", "!==", "==", "!="].includes(parent.operator)
    )
      return;

    const attribute = ancestors.findLast(
      (each) => each.type === "JSXAttribute",
    );

    const expression = ancestors.findLastIndex(
      (each) => each.type === "JSXExpressionContainer",
    );

    const attributeAt = ancestors.findLastIndex(
      (each) => each.type === "JSXAttribute",
    );

    const inContent =
      node.type === "JSXText" ||
      (expression > attributeAt &&
        ancestors[expression - 1]?.type !== "JSXAttribute");

    const binding = ancestors.findLast(
      (each) => each.type === "VariableDeclarator",
    );

    const marker =
      binding?.type === "VariableDeclarator" &&
      binding.id.type === "Identifier" &&
      binding.id.name === "RECOMMENDED" &&
      node.type === "StringLiteral" &&
      node.value === " (recommended)";

    if (marker) return;

    const textBinding =
      binding?.type === "VariableDeclarator" &&
      binding.id.type === "Identifier" &&
      used.has(binding.id.name) &&
      binding.init &&
      ![
        "ArrowFunctionExpression",
        "FunctionExpression",
        "CallExpression",
      ].includes(binding.init.type);

    const uiAttribute =
      attribute?.type === "JSXAttribute" &&
      attribute.name.type === "JSXIdentifier" &&
      UI_ATTRIBUTES.test(attribute.name.name);

    if (attribute && !uiAttribute && !inContent) return;

    if (
      (parent?.type === "ObjectProperty" && parent.key === node) ||
      parent?.type === "MemberExpression"
    )
      return;

    const holder = ancestors.at(-2);

    // Solid splitProps key arrays select properties; their names never render as copy.
    if (
      parent?.type === "ArrayExpression" &&
      holder?.type === "CallExpression" &&
      holder.callee.type === "Identifier" &&
      holder.callee.name === "splitProps" &&
      holder.arguments.indexOf(parent) > 0
    )
      return;

    if (
      parent?.type === "ArrayExpression" &&
      holder?.type === "ObjectProperty" &&
      holder.key.type === "Identifier" &&
      holder.key.name === "chords"
    )
      return;

    // A DOM event name given to an event-listener primitive is structure, never copy.
    if (
      parent?.type === "CallExpression" &&
      parent.callee.type === "Identifier" &&
      /^(create|make)EventListener$/.test(parent.callee.name) &&
      parent.arguments[1] === node
    )
      return;
    let text: string;

    if (node.type === "JSXText") text = node.value.trim();
    else if (node.type === "StringLiteral") text = node.value;
    else if (node.type === "TemplateLiteral") {
      if (
        !uiAttribute &&
        node.quasis.every((part) => !/[a-zA-Z]/.test(part.value.cooked ?? ""))
      )
        return;
      text = node.quasis.map((part) => part.value.cooked ?? "").join(" ");

      if (
        text.endsWith("px") ||
        /^(alt\+Digit|<a href=|no (row|node)|WebGL renderer)/.test(text)
      )
        return;
    } else return;

    if (
      !text.trim() ||
      (STRUCTURE.has(text) && !uiAttribute && !inContent && !textBinding) ||
      /^(--|\.|\[|#|var\(|translate|calc\(|rgba|https|url\(|@|\.\.\/|\/|[Mm]-?[\d.])/.test(
        text,
      )
    )
      return;

    if (
      node.type === "JSXText" ||
      uiAttribute ||
      uiSetter ||
      inContent ||
      textBinding ||
      (parent?.type === "NewExpression" &&
        parent.callee.type === "Identifier" &&
        parent.callee.name.endsWith("Error")) ||
      /^[A-Z]/.test(text) ||
      /\s[a-zA-Z]/.test(text) ||
      parent?.type === "ReturnStatement"
    ) {
      found.push({ line: node.loc?.start.line ?? 0, text });
    }
  });

  return found;
};

it("u471_every_app_authored_string_comes_from_the_catalogue", () => {
  const missing = sources().flatMap((file) =>
    candidates(readFileSync(join(ROOT, file), "utf8")).map(
      ({ line, text }) => `${file}:${line}: ${text}`,
    ),
  );

  expect(missing).toEqual([]);
});

it("u471_no_supervisor_in_app_copy", () => {
  const found: string[] = [];

  const read = (file: string, text: string) => {
    if (/\bsupervisors?\b/i.test(text)) found.push(`${file}: ${text}`);
  };

  const catalogues = files().filter(catalogue);

  for (const file of catalogues) {
    visit(
      parse(readFileSync(join(ROOT, file), "utf8"), {
        sourceType: "module",
        plugins: ["typescript"],
      }),
      [],
      (node, ancestors) => {
        const parent = ancestors.at(-1);

        if (
          ancestors.some(
            (each) =>
              each.type.startsWith("TS") &&
              each.type !== "TSAsExpression" &&
              each.type !== "TSSatisfiesExpression",
          ) ||
          parent?.type === "ImportDeclaration" ||
          (parent?.type === "ObjectProperty" && parent.key === node)
        )
          return;

        if (node.type === "StringLiteral") read(file, node.value);

        if (node.type === "TemplateElement")
          read(file, node.value.cooked ?? node.value.raw);
      },
    );
  }

  // The native producers accept catalogue labels unchanged. Inspect only their
  // authored title arguments and (id, title) entries, never ids or supplied names.
  for (const file of [
    "crates/desktop/src/menu.rs",
    "crates/native/src/menu.rs",
  ]) {
    const source = readFileSync(join(ROOT, "../../..", file), "utf8").split(
      "#[cfg(test)]",
    )[0]!;

    for (const match of source.matchAll(
      /(?:MenuItem|Submenu)::with_id\([^,]+,\s*"[^"]*",\s*"([^"]*)"|\("[^"]*",\s*"([^"]*)"\)|itemWithTitle:\s*&\*NSString::from_str\("([^"]*)"\)/g,
    ))
      read(file, match[1] ?? match[2] ?? match[3]!);
  }

  expect(found).toEqual([]);
});

it("u471_catalogue_distinguishes_internal_fallback_props_from_app_copy", () => {
  expect(
    candidates(`
    let restored: "none" | "current" | "selected" = "none";
    const label = "recover";
    const failure = new Error("recovery failed");
    const view = <Show fallback={<RenameField restored={restored} aria-label="rename">
      Rename project{format(label)}
    </RenameField>} />;
    document.fonts.load(\`\${style} \${size}px \${family}\`);
    rows?.querySelectorAll("button.ask-line");
    row?.setAttribute("aria-label", "Open row");
    const menu = <Tip>{trigger => {
      const [, attributes] = splitProps(trigger({ "aria-label": "Choose colour" }), ["value"], ["title"]);
      return <Menu.Trigger {...attributes}>Choose colour</Menu.Trigger>;
    }}</Tip>;
  `),
  ).toEqual([
    { line: 3, text: "recover" },
    { line: 4, text: "recovery failed" },
    { line: 5, text: "rename" },
    { line: 5, text: "Rename project" },
    { line: 10, text: "Open row" },
    { line: 12, text: "Choose colour" },
    { line: 13, text: "Choose colour" },
  ]);
});

// The catalogue scan above still proves every production string; these cases distinguish source markup from authored words.
it("u471_serialized_pad_wrappers_are_structure_while_authored_text_is_copy", () => {
  expect(
    candidates(
      'const colour = `<span data-pad-color="${colour}">${body}</span>`; const highlight = `<mark>${body}</mark>`;',
    ),
  ).toEqual([]);
  expect(candidates("const text = `<mark>Read this</mark>`;")).toEqual([
    { line: 1, text: "<mark>Read this</mark>" },
  ]);
  expect(candidates('const text = `<mark>${"Read this"}</mark>`;')).toEqual([
    { line: 1, text: "Read this" },
  ]);
});

it("u471_action_labels_describe_the_existing_action_retry_supervisor", async () => {
  const { app, connected } = await mountRailAndPane([workstream("w")]);

  app.handlers["rail.startDoor"] = () => {
    throw new RpcError(-32602, "keep THIS launch failure 🧭");
  };

  connected.rail.select("w");
  flush();
  fireEvent.click(
    (await screen.findAllByRole("button", { name: copy.start })).find(
      (button) => button.closest(".pane-door"),
    )!,
  );

  const retry = (
    await screen.findAllByRole("button", { name: copy.retry })
  ).find((button) => button.closest(".pane-door"))!;

  expect(notices("alert")).toHaveLength(1);
  app.handlers["rail.startDoor"] = () => door("w", "working", "starting");
  fireEvent.click(retry);
  await waitFor(() =>
    expect(
      app.calls
        .filter((call) => call.method === "rail.startDoor")
        .map((call) => call.params),
    ).toEqual([
      { id: "w", cols: 100, rows: 30 },
      { id: "w", cols: 100, rows: 30 },
    ]),
  );
  expect(connected.rail.selected()).toBe("w");
  expect(
    app.calls.filter((call) => call.method === "rail.createWorkstream"),
  ).toEqual([]);
});
