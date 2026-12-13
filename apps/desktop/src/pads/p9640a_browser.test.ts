import { execFile } from "node:child_process";
import { promisify } from "node:util";
import { afterAll, beforeAll, expect, it } from "vitest";
import { appServer } from "../testing/appServer";
import type { AppServer } from "../testing/appServer";
import { editWalk } from "./editWalkBrowser";
import { openPadsSearch } from "../testing/padsSearch";

const execute = promisify(execFile);

const session = `p9640a-${process.pid}`;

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
    await browser("close");
  } finally {
    await server?.close();
  }
}, 180_000);

/** A resized table draws 720 px wide, so a wider first column takes the table past the Pad's width. */
const source = "before\n\n| A | B | C |\n|---|----------|-----|\n| one | two | six |\n\nafter\n";

const open = async () => {
  await browser("open", `${server.resolvedUrls.local[0]}src/ui/u498.html`);
  await browser("eval", "localStorage.clear()");
  await browser("open", `${server.resolvedUrls.local[0]}harness.html?view=workstreams&items=1&tabs=1&seed=tree-40`);
  await browser("wait", "#shelf-tab-pads");
  await browser("eval", `window.__fake.app.rpc('pad.write', ${JSON.stringify({ name: "pad-3", text: source })})`);
  await browser("eval", "(() => { const tab = document.querySelector('#shelf-tab-pads'); if (tab.getAttribute('aria-expanded') !== 'true') tab.click(); })()");
  await browser("wait", ".pads-count-line");
  await browser("eval", openPadsSearch);
  await browser("wait", "[data-shelf-row] .pad-name");
  await browser("eval", `[...document.querySelectorAll('[data-shelf-row] .pad-name')].find(row => row.textContent === "pad-3").focus()`);
  await browser("wait", "--fn", "document.activeElement?.matches('.pad-name')");
  await browser("press", "Enter");
  await editWalk(browser);
  await browser("wait", "--fn", "!!document.querySelector('.ProseMirror table td')");
};

const handle = () => evaluate(`(() => {
  const cell = document.querySelector('.ProseMirror table tr:first-child > *').getBoundingClientRect();
  return { edge: cell.right, middle: (cell.top + cell.bottom) / 2 };
})()`);

/** A point inside each block of the Pad, to move the pointer to. */
const blockPoints = (): Promise<number[][]> => evaluate(`[...document.querySelectorAll('.ProseMirror > *')].map(block => {
  const box = block.getBoundingClientRect();
  return [Math.round(box.left + 8), Math.round(box.top + 8)];
})`);

/** The page keeps where the pointer last moved, and the spots it was marked at. */
const followPointer = () => browser("eval", "window.__marks = []; document.addEventListener('pointermove', event => { window.__pointer = [event.clientX, event.clientY]; }, true); true");

const markPointer = () => browser("eval", "window.__marks.push(window.__pointer); true");

/** Which block a press at each marked spot lands on, and which header cell a press just left and just right of the pointer lands on. */
const hits = (): Promise<{ blocks: number[]; cells: number[] }> => evaluate(`(() => {
  const blocks = [...document.querySelectorAll('.ProseMirror > *')];
  const cells = [...document.querySelectorAll('.ProseMirror table tr:first-child > *')];
  const [x, y] = window.__pointer;
  return {
    blocks: window.__marks.map(([left, top]) => blocks.findIndex(block => block.contains(document.elementFromPoint(left, top)))),
    cells: [x - 4, x + 8].map(left => cells.findIndex(cell => cell.contains(document.elementFromPoint(left, y)))),
  };
})()`);

const widths = (): Promise<number[]> => evaluate("[...document.querySelectorAll('.ProseMirror table tr:first-child > *')].map(cell => Number(cell.getAttribute('data-colwidth')))");

const saved = async () => {
  await browser("click", ".pad-head-name");
  await browser("wait", "--fn", "window.__fake.app.calls.some(c => c.method === 'pad.write')");

  return evaluate("window.__fake.app.rpc('pad.read', { name: 'pad-3' }).then(pad => pad.text)");
};

/** Presses 2 px inside the first column's edge and moves `delta` px in four steps; returns what a press beside the pointer lands on before the last step and after release. */
const dragBy = async (delta: number) => {
  const { edge, middle } = await handle();
  const x = (step: number) => String(Math.round(edge - 2 + (delta * step) / 4));
  const y = String(Math.round(middle));

  await browser("mouse", "move", x(0), y);
  await browser("mouse", "down");

  for (let step = 1; step <= 3; step++) await browser("mouse", "move", x(step), y);

  const during = await hits();

  await browser("mouse", "move", x(4), y);
  await browser("mouse", "up");

  return { during, after: await hits() };
};

it("p9640a_drag_resizes_columns_in_place_with_a_minimum", async () => {
  await open();
  await followPointer();

  for (const [x = 0, y = 0] of await blockPoints()) {
    await browser("mouse", "move", String(x), String(y));
    await markPointer();
  }

  const inPlace = { blocks: [0, 1, 2], cells: [0, 1] };

  // The edge stays under the pointer as it moves and where it is let go, and each block is still where it was.
  expect(await dragBy(160)).toEqual({ during: inPlace, after: inPlace });

  await dragBy(-400);
  expect((await widths())[0]).toBe(72);

  const text = await saved();
  const lines = text.split("\n");

  expect(lines[0]).toBe("before");
  expect(lines.at(-2)).toBe("after");
  expect(lines[3]).toMatch(/^\|-{3,}\|-{3,}\|-{3,}\|$/);
  expect(lines[3]).not.toBe("|---|----------|-----|");
}, 180_000);
