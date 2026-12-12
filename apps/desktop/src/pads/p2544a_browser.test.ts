import { execFile } from "node:child_process";
import { mkdir, writeFile } from "node:fs/promises";
import { join } from "node:path";
import { captureDir } from "../testing/captures";
import { promisify } from "node:util";
import { afterAll, beforeAll, expect, it } from "vitest";
import { appServer } from "../testing/appServer";
import type { AppServer } from "../testing/appServer";
import { editWalk } from "./editWalkBrowser";

const execute = promisify(execFile);

const session = `p2544a-${process.pid}`;

let server: AppServer;

const browser = async (...args: string[]) => {
  const { stdout } = await execute("agent-browser", ["--session", session, ...args], { timeout: 60_000 });

  return stdout;
};

const evaluate = async (source: string) => JSON.parse(await browser("eval", source));

beforeAll(async () => {
  server = await appServer();
  await browser("set", "viewport", "1512", "950");
}, 90_000);

afterAll(async () => {
  try {
    await captureLists();
  } finally {
    await browser("close");
    await server?.close();
  }
}, 180_000);

const open = async (readonly = false, text?: string) => {
  await browser("open", `${server.resolvedUrls.local[0]}src/ui/u498.html`);
  // Each case starts with fresh durable drafts; in-case reopen still exercises retention.
  await browser("eval", "localStorage.clear()");
  await browser("open", `${server.resolvedUrls.local[0]}harness.html?view=workstreams&items=1&tabs=1&seed=tree-40`);
  await browser("wait", "#shelf-tab-pads");

  if (text !== undefined) await browser("eval", `window.__fake.app.rpc('pad.write', ${JSON.stringify({name: "pad-3", text})})`);

  await browser("eval", "(() => { const tab = document.querySelector('#shelf-tab-pads'); if (tab.getAttribute('aria-expanded') !== 'true') tab.click(); })()");
  await browser("wait", "[data-shelf-row] .pad-name");
  await browser("eval", `[...document.querySelectorAll('[data-shelf-row] .pad-name')].find(row => row.textContent === "${readonly ? "pad-2" : "pad-3"}").focus()`);
  await browser("wait", "--fn", "document.activeElement?.matches('.pad-name')");
  await browser("press", "Enter");

  if (!readonly) await editWalk(browser);
  await browser("wait", ".ProseMirror");
};

const slash = async () => {
  await browser("wait", ".ProseMirror[contenteditable=true]");
  await browser("focus", ".ProseMirror");
  await browser("press", "Control+End");
  await browser("press", "Enter");
  await browser("keyboard", "type", "/");
};

it("p2544a_slash_menu_pointer_and_keys", async () => {
  await open();
  await slash();
  await browser("wait", ".milkdown-slash-menu[data-show=true]");
  expect(await evaluate(`(() => {
    const field = document.querySelector('.ProseMirror');
    const active = document.getElementById(field.getAttribute('aria-activedescendant'));
    return [document.getElementById(field.getAttribute('aria-controls'))?.getAttribute('role'),
      active?.getAttribute('role'), active?.getAttribute('aria-selected'), active?.dataset.index];
  })()`)).toEqual(["listbox", "option", "true", "0"]);
  await browser("click", ".milkdown-slash-menu li[data-index='1']");
  await browser("keyboard", "type", "Pointer heading");
  expect(await evaluate("document.querySelector('.ProseMirror h1:last-child')?.textContent")).toBe("Pointer heading");
  await browser("press", "Enter");
  await browser("keyboard", "type", "/");
  await browser("wait", ".milkdown-slash-menu[data-show=true]");
  await browser("press", "ArrowDown");
  expect(await evaluate(`document.getElementById(document.querySelector('.ProseMirror')
    .getAttribute('aria-activedescendant'))?.dataset.index`)).toBe("1");
  await browser("press", "ArrowDown");
  await browser("press", "ArrowUp");
  await browser("press", "Enter");
  await browser("keyboard", "type", "Keyboard heading");
  expect(await evaluate("document.querySelector('.ProseMirror h1:last-child')?.textContent")).toBe("Keyboard heading");
  await browser("press", "Enter");
  await browser("keyboard", "type", "/");
  await browser("wait", ".milkdown-slash-menu[data-show=true]");
  const before = await evaluate("document.querySelector('.ProseMirror').textContent");

  await browser("press", "Escape");
  expect(await evaluate("document.querySelector('.ProseMirror').hasAttribute('aria-activedescendant')")).toBe(false);
  expect(await evaluate("document.querySelector('.ProseMirror').textContent")).toBe(before);
  await browser("keyboard", "type", "continued");
  expect(await evaluate("document.querySelector('.ProseMirror').textContent.endsWith('/continued')")).toBe(true);
}, 180_000);

it("p2544a_drag_reorders_and_saves", async () => {
  await open(false, "First paragraph\n\nSecond paragraph\n\nThird paragraph\n");
  await browser("hover", ".ProseMirror p:nth-child(3)");
  await browser("wait", ".milkdown-block-handle[data-show=true]");
  await browser("drag", ".milkdown-block-handle .operation-item:last-child", ".ProseMirror p:first-child");
  expect(await evaluate("[...document.querySelectorAll('.ProseMirror p')].map(p => p.textContent)")).toEqual([
    "First paragraph", "Third paragraph", "Second paragraph",
  ]);
  await browser("click", ".pad-head-name");
  await browser("wait", "--fn", "window.__fake.app.calls.some(c => c.method === 'pad.write')");
  expect(await evaluate("window.__fake.app.rpc('pad.read', { name: 'pad-3' }).then(pad => pad.text)")).toBe(
    "First paragraph\n\nThird paragraph\n\nSecond paragraph\n",
  );
}, 180_000);

const visualSource = 'Agent prose.\n\n```mermaid\ngraph LR\nA-->B\n```\n\n```excalidraw\n{"type":"excalidraw","elements":[]}\n```\n\nTail prose.\n';

it("p2544e_visual_blocks_survive_autosave", async () => {
  await open(false, visualSource);
  await browser("wait", ".visual-mermaid svg");
  await browser("wait", ".visual-drawing .excalidraw");
  await browser("focus", ".ProseMirror");
  await browser("press", "Control+Home");
  await browser("keyboard", "type", "Reviewed ");
  const source = () => evaluate("window.__fake.app.rpc('pad.read', {name:'pad-3'}).then(p => p.text)");
  const edited = `Reviewed ${visualSource}`;
  await expect.poll(source, { timeout: 30_000 }).toBe(edited);
  await browser("click", ".drawer .close");
  await browser("wait", "--fn", "!document.querySelector('.drawer .ProseMirror')");
  // The Pad was read in its Drawer, so it returns in a closed fold (U7499a): the folds open until its row takes focus.
  await browser("wait", "--fn", "(() => { document.querySelectorAll('.pads-count-line[aria-expanded=false]').forEach(fold => fold.click()); const row = [...document.querySelectorAll('[data-shelf-row] .pad-name')].find(row => row.textContent === 'pad-3'); row?.focus(); return !!row && document.activeElement === row; })()");
  await browser("wait", "--fn", "document.activeElement?.matches('.pad-name')");
  await browser("press", "Enter");
  await editWalk(browser);
  await browser("wait", ".visual-mermaid svg");
  await browser("wait", ".visual-drawing .excalidraw");
  await browser("click", ".visual-mermaid");
  await browser("wait", ".visual-source.is-open");
  await browser("press", "End");
  await browser("press", "ArrowDown");
  await browser("press", "End");
  await browser("press", "Backspace");
  await browser("keyboard", "type", "C");
  await expect.poll(source, { timeout: 30_000 }).toBe(edited.replace("A-->B", "A-->C"));
  await browser("click", ".ProseMirror p:first-of-type");
  await browser("wait", ".visual-mermaid svg");
  expect(await evaluate("Boolean(document.querySelector('.visual-drawing .excalidraw'))")).toBe(true);
  await browser("scrollintoview", ".visual-drawing canvas.interactive");
  await browser("click", ".visual-drawing-edit");
  await browser("click", ".visual-drawing label:has([data-testid=toolbar-rectangle])");

  const point = await evaluate(`(() => {
    const rect = document.querySelector('.visual-drawing canvas.interactive').getBoundingClientRect();
    return {x: Math.round(rect.x + rect.width * 0.65), y: Math.round(rect.y + rect.height * 0.6)};
  })()`);

  await browser("mouse", "move", String(point.x), String(point.y));
  await browser("mouse", "down");
  await browser("mouse", "move", String(point.x + 80), String(point.y + 60));
  await browser("mouse", "up");

  const afterMermaid = edited.replace("A-->B", "A-->C");

  await expect.poll(source, { timeout: 20_000 }).not.toBe(afterMermaid);
  await expect.poll(source, { timeout: 30_000 }).toContain('"rectangle"');

  const drawn: string = await source();
  const drawing = drawn.match(/```excalidraw\n([\s\S]*?)\n```/);

  expect(JSON.parse(drawing?.[1] ?? "null")).toMatchObject({ elements: [{ type: "rectangle" }] });
  expect(drawn.replace(/```excalidraw\n[\s\S]*?\n```/, '```excalidraw\n{"type":"excalidraw","elements":[]}\n```')).toBe(afterMermaid);
}, 240_000);


// U5559a/b are rendered policy: this observer supplies evidence, never layout assertions.
const captureLists = async () => {
  const outputs = [captureDir("U5559a"), captureDir("U5559b")];

  if (!outputs.some(Boolean)) return;

  const long = "Keep the reading column comfortable while this deliberately long item wraps onto continuation lines at every nesting depth, preserving enough room to read the complete explanation without losing its marker. ";
  let text = "# List spacing\n\nParagraphs establish the reading edge.\n\n";

  for (const [title, marker] of [["Bullets", "-"], ["Numbers", "9."], ["Tasks", "- [ ]"]]) {
    text += `## ${title}\n\n`;

    for (let depth = 0; depth < 3; depth++) text += `${"    ".repeat(depth)}${marker === "9." && depth ? "1." : marker} ${long}\n`;

    if (title === "Numbers") text += `10. ${long}\n`;

    if (title === "Tasks") text += "- [x] Completed work remains readable.\n";
    text += "\n";
  }

  text += `## Mixed nesting\n\n- ${long}\n    1. ${long}\n        - [ ] ${long}\n`;
  await browser("set", "viewport", "1512", "950");

  const capture = async (index: number, name: string) => {
    const output = outputs[index];

    if (!output) return;
    await mkdir(join(output, "head"), { recursive: true });
    await browser("screenshot", join(output, "head", `${name}.png`));
    await writeFile(join(output, "head", `${name}.checks.json`), JSON.stringify(await evaluate("window.__checks()"), null, 2));
  };

  const video = outputs[1] ?? outputs[0]!;

  await mkdir(join(video, "head"), { recursive: true });
  await browser("record", "start", join(video, "head", "lists.webm"));
  // Recording creates a new browser context, so apply its media emulation afterward.
  await browser("set", "media", "dark");
  await open(false, text);

  for (const title of ["bullets", "numbers", "tasks", "mixed-nesting"]) {
    await evaluate(`document.getElementById(${JSON.stringify(title)}).scrollIntoView({block: 'start'})`);
    await browser("focus", ".ProseMirror");
    await capture(0, title);

    for (let depth = 0; depth < 3; depth++) {
      const point = await evaluate(`(() => {
        const p = document.getElementById(${JSON.stringify(title)}).nextElementSibling.querySelectorAll('p')[${depth}];
        p.scrollIntoView({block: 'center'});
        const r = p.getBoundingClientRect();
        return {x: r.x + 20, y: r.y + 10};
      })()`);

      await browser("mouse", "move", String(Math.round(point.x)), String(Math.round(point.y)));
      await browser("wait", ".milkdown-block-handle[data-show=true]");
      await capture(1, `${title}-depth-${depth + 1}`);
    }
  }

  await evaluate("window.__fake.failNext(-32000, 'Pad save rejected: disk is full. Free space and retry.', 'pad.write')");
  await browser("focus", ".ProseMirror");
  await browser("press", "Control+End");
  await browser("keyboard", "type", "Retained draft");
  await browser("click", ".pad-head-name");
  await browser("wait", "--fn", "document.body.textContent.includes('disk is full')");
  await capture(0, "rejected-save");

  // Exercise the existing read-only binding; no product navigation mode is added.
  await evaluate(`(async () => {
    const source = await (await fetch('/src/pads/PadRichEditor.tsx')).text();
    const dependencies = source.split('"').filter(path => path.includes('/deps/'));
    const { createComponent } = await import(dependencies.find(path => path.includes('/solid-js.js')));
    const { render } = await import(dependencies.find(path => path.includes('/@solidjs_web.js')));
    const { default: PadRichEditor } = await import('/src/pads/PadRichEditor.tsx');
    const original = document.querySelector('.pad-body > .pad-editor');
    original.style.display = 'none';
    const root = document.createElement('div');
    original.parentElement.append(root);
    window.__disposeReadonly = render(() => createComponent(PadRichEditor, {
      text: ${JSON.stringify(text)}, readonly: true,
      onChange() {}, onText() {}, onBlur() {}, onReady() {}
    }), root);
  })()`);
  await browser("wait", ".pad-readonly .ProseMirror[contenteditable=false]");

  for (const title of ["bullets", "numbers", "tasks", "mixed-nesting"]) {
    await evaluate(`document.querySelector('.pad-readonly #${title}').scrollIntoView({block: 'center'})`);
    await capture(0, `readonly-${title}`);
  }

  await evaluate("window.__disposeReadonly()");
  await browser("record", "stop");
};
