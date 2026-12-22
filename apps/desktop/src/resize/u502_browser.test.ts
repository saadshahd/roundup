import { afterAll, afterEach, beforeAll, describe, expect, it, vi } from "vitest";
import { chromePath, openPage } from "../testing/chromePage";
import type { ChromePage } from "../testing/chromePage";

const found = chromePath();

const run = found || process.env["CI"] ? describe : describe.skip;

const SHIFT = 8;

const META = 4;

let page: ChromePage;

beforeAll(async () => {
  if (!found) throw new Error("U502 needs a Chrome binary: set CHROME_PATH");

  page = await openPage(found);
}, 90_000);

afterEach(async () => {
  await page.call(`() => localStorage.clear()`);
});

afterAll(async () => {
  await page?.close();
});

const EDGES = { rail: { label: "Resize Rail", panel: ".rail", min: 312, max: 480, reset: 348 }, shelf: { label: "Resize Bench", panel: ".shelf", min: 240, max: 560, reset: 320 } } as const;

type Edge = (typeof EDGES)[keyof typeof EDGES];

const load = async (width: number) => {
  await page.load("/harness.html?view=workstreams&items=1&tabs=1&seed=tree-40", width, 800);
  await page.until(`() => Boolean(document.querySelector('.rail-actions button')) && Boolean(document.querySelector('[aria-label="Resize Bench"]'))`);
  await page.call(`() => { window.__commits = 0; const set = Storage.prototype.setItem; Storage.prototype.setItem = function (key, value) { if (String(key).startsWith('roundup:viewer')) window.__commits += 1; return set.call(this, key, value); }; }`);
};

const commits = () => page.call<number>(`() => window.__commits`);

const value = (edge: Edge) => page.call<number>(`() => parseInt(document.querySelector('[aria-label="${edge.label}"]').getAttribute("aria-valuetext"))`);

const tabTo = async (edge: Edge) => {
  await page.call(`() => {
    const tabbable = [...document.querySelectorAll('a[href], button, input, textarea, select, [tabindex]')].filter((el) => el.tabIndex >= 0 && !el.disabled && el.getClientRects().length > 0);
    const at = tabbable.indexOf(document.querySelector('[aria-label="${edge.label}"]'));
    if (at < 1) throw new Error("the edge is not in the Tab order");
    tabbable[at - 1].focus();
  }`);
  await page.press("Tab", "Tab");
  expect(await page.call<string | null>(`() => document.activeElement?.getAttribute("aria-label") ?? null`)).toBe(edge.label);
};

const settled = (edge: Edge, px: number) => page.until(`() => document.querySelector("${edge.panel}").getBoundingClientRect().width === ${px} && parseInt(document.querySelector('[aria-label="${edge.label}"]').getAttribute("aria-valuetext")) === ${px}`);

const drag = async (edge: Edge, by: number, finish: "release" | "escape", kept?: () => Promise<void>) => {
  const at = await page.call<{ x: number; y: number }>(`() => { const r = document.querySelector('[aria-label="${edge.label}"]').getBoundingClientRect(); return { x: (r.left + r.right) / 2, y: 200 }; }`);

  await page.down(at.x, at.y);
  await page.pointer("move", at.x + by / 2, at.y);
  await page.pointer("move", at.x + by, at.y);

  await kept?.();

  if (finish === "escape") await page.press("Escape", "Escape");

  await page.release(at.x + by, at.y);
};

run("u502 resize edges use the shared Splitter", () => {
  vi.setConfig({ testTimeout: 60_000 });

  it("u502_rail_arrow_keys_resize", async () => {
    await load(1280);
    await tabTo(EDGES.rail);
    expect(await page.call<string>(`() => document.activeElement.getAttribute("role") + "/" + document.activeElement.getAttribute("aria-orientation")`)).toBe("separator/vertical");
    await page.press("ArrowRight", "ArrowRight");
    await settled(EDGES.rail, 364);
    expect(await commits()).toBe(1);
    await page.press("ArrowLeft", "ArrowLeft");
    await settled(EDGES.rail, 348);
    expect(await commits()).toBe(2);
    expect(await value(EDGES.rail)).toBe(348);
  });

  it("u502_rail_reset_limits_and_persistence", async () => {
    await load(1280);
    await tabTo(EDGES.rail);
    await page.press("ArrowRight", "ArrowRight", SHIFT);
    await settled(EDGES.rail, 412);
    await page.press("End", "End");
    await settled(EDGES.rail, 480);
    await page.press("Home", "Home");
    await settled(EDGES.rail, 56);
    await page.press("Enter", "Enter");
    await settled(EDGES.rail, 348);
    await page.press("End", "End");
    await settled(EDGES.rail, 480);

    const at = await page.call<{ x: number; y: number }>(`() => { const r = document.querySelector('[aria-label="Resize Rail"]').getBoundingClientRect(); return { x: (r.left + r.right) / 2, y: 200 }; }`);

    await page.doubleClick(at.x, at.y);
    await settled(EDGES.rail, 348);
    await page.press("ArrowRight", "ArrowRight");
    await settled(EDGES.rail, 364);
    await page.load("/harness.html?view=workstreams&items=1&tabs=1&seed=tree-40", 1280, 800);
    await page.until(`() => Boolean(document.querySelector('[aria-label="Resize Rail"]'))`);
    await settled(EDGES.rail, 364);
  });

  it("u502_shelf_keys_and_visibility", async () => {
    await load(1280);
    await tabTo(EDGES.shelf);
    await page.press("ArrowLeft", "ArrowLeft");
    await settled(EDGES.shelf, 336);
    await page.press("ArrowRight", "ArrowRight");
    await settled(EDGES.shelf, 320);
    await page.press("Home", "Home");
    await settled(EDGES.shelf, 240);
    await page.press("End", "End");
    await settled(EDGES.shelf, 560);
    await page.press("Enter", "Enter");
    await settled(EDGES.shelf, 320);
    await page.press("k", "KeyK", META);
    await page.press("b", "KeyB");
    await page.until(`() => !document.querySelector('[aria-label="Resize Bench"]') || document.querySelector('[aria-label="Resize Bench"]').closest("[hidden]") !== null`);
    expect(await page.call<boolean>(`() => { const edge = document.querySelector('[aria-label="Resize Bench"]'); return !edge || edge.tabIndex < 0 || edge.closest("[hidden]") !== null; }`)).toBe(true);
  });

  it("u502_drag_commit_and_cancel", async () => {
    await load(1280);
    await drag(EDGES.rail, 72, "release");
    await settled(EDGES.rail, 420);
    expect(await commits()).toBe(1);
    await drag(EDGES.rail, 900, "release");
    await settled(EDGES.rail, 480);
    await drag(EDGES.rail, -900, "release");
    await settled(EDGES.rail, 56);

    const committed = await commits();

    await drag(EDGES.rail, 100, "escape");
    await settled(EDGES.rail, 56);
    expect(await commits()).toBe(committed);
    await drag(EDGES.shelf, -100, "release");
    await settled(EDGES.shelf, 420);
    await drag(EDGES.shelf, -900, "release");
    await settled(EDGES.shelf, 560);
    await drag(EDGES.shelf, 900, "release");
    await settled(EDGES.shelf, 240);
  });

  it("u502_resize_preserves_terminal_fit", async () => {
    await load(1280);
    await page.call(`() => document.querySelector('.rail [data-id="agent-4"] .name').click()`);
    await page.until(`() => document.querySelector(".xterm-screen")`);
    await page.call(`() => window.__terminals.get('t-agent-4').ready`);
    await page.until(`() => window.__fake.app.calls.some((call) => call.method === "terminal.resize" && call.params.id === "t-agent-4")`);

    const frames = () => page.call(`() => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done)))`);
    const resizes = () => page.call<number>(`() => window.__fake.app.calls.filter((call) => call.method === "terminal.resize").length`);

    for (const [edge, by, width] of [[EDGES.rail, 72, 420], [EDGES.shelf, -100, 420]] as const) {
      await frames();

      const before = await resizes();

      await drag(edge, by, "release", async () => {
        await page.call(`() => window.__fake.app.emitOutput("t-agent-4", "U502 ${edge.label}\\r\\n")`);
        await page.until(`() => window.__terminals.get("t-agent-4").serialize().data.includes("U502 ${edge.label}")`);
        await frames();
        expect(await resizes() - before).toBe(0);
      });
      await settled(edge, width);
      await frames();
      expect(await resizes() - before).toBe(1);
    }
  });
});
