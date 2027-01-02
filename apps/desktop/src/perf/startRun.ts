import type { Browser, BrowserContext, Page } from "playwright";
import { SURFACES } from "./startMeasure";
import type { Stage, StartPair, StartReadings, Surface } from "./startMeasure";

declare global {
  interface Window {
    __firstRailRow?: number;
  }
}

const OPEN: Record<Surface, { target: string; ready: string; event: "dblclick" | "click" | "both"; prepare: "todos" | "pads" | "changes" }> = {
  todo: { target: '.todo-row[data-todo="1"] .todo-row-button', ready: ".todo-detail", event: "both", prepare: "todos" },
  pad: { target: "[data-shelf-row][data-pad] .pad-name", ready: "[data-walk], .ProseMirror", event: "both", prepare: "pads" },
  changes: { target: '.rail-row[data-id="agent-1"] .changes-icon', ready: ".changes-side .changes-tree [data-row]", event: "click", prepare: "changes" },
};

const HARNESS = "harness.html?seed=tree-40&view=workstreams&items=1&tabs=1";

const timeOpen = (page: Page, { target, ready, event }: (typeof OPEN)[Surface]) => page.evaluate(({ target, ready, event }) => new Promise<number>((resolve, reject) => {
  const element = document.querySelector(target);

  if (!element) return reject(new Error(`no ${target} to open`));
  const start = performance.now();

  const settled = () => {
    const found = document.querySelector(ready);

    if (!found) return false;
    found.getBoundingClientRect();
    resolve(performance.now() - start);

    return true;
  };

  const watch = new MutationObserver(() => { if (settled()) watch.disconnect(); });

  watch.observe(document, { childList: true, subtree: true, attributes: true });
  setTimeout(() => { watch.disconnect(); reject(new Error(`${ready} never laid out`)); }, 5000);

  for (const type of event === "both" ? ["click", "dblclick"] : [event]) element.dispatchEvent(new MouseEvent(type, { bubbles: true, cancelable: true, detail: type === "dblclick" ? 2 : 1 }));

  if (settled()) watch.disconnect();
}), { target, ready, event });

const PROBE = () => {
  localStorage.clear();
  new MutationObserver((_records, watch) => {
    if (!document.querySelector(".rail-row")) return;
    window.__firstRailRow = performance.now();
    watch.disconnect();
  }).observe(document, { childList: true, subtree: true });
};

const openSurface = async (page: Page, surface: Surface) => {
  const { prepare } = OPEN[surface];

  if (prepare !== "changes") await page.evaluate(tab => document.querySelector<HTMLElement>(`#shelf-tab-${tab}`)?.click(), prepare);

  if (prepare === "pads") {
    await page.waitForSelector(".pads-search, .pads-count-line, [data-shelf-row][data-pad]", { state: "attached" });
    await page.evaluate(() => document.querySelector<HTMLElement>(".pads-count-line[aria-expanded=false]")?.click());
  }

  if (prepare === "changes") {
    await page.evaluate(() => {
      window.__fake.app.handlers["agent.ownedChanges"] = () => ({ groups: [{ repo: "/p", checkout: "/p", branch: "main", base: "main", base_commit: "1111111", files: [{ path: "a.ts", status: "modified", line: 1, counts: { added: 3, removed: 1 }, blob: null }] }] });
      window.__fake.setStatus("agent-1", "idle", "idle");
    });
  }

  await page.waitForSelector(OPEN[surface].target, { state: "attached" });

  return timeOpen(page, OPEN[surface]);
};

const measureLoad = async (context: BrowserContext, origin: string, surfaces: readonly Surface[]) => {
  const page = await context.newPage();

  try {
    await page.goto(new URL(HARNESS, origin).href);
    await page.waitForSelector(".rail-row");
    await page.waitForLoadState("networkidle");
    await page.waitForSelector("#shelf-tab-pads");

    const firstRailRow = await page.evaluate(() => window.__firstRailRow);

    if (firstRailRow === undefined) throw new Error("the page never showed a Rail row");

    const opens = { pad: 0, todo: 0, changes: 0 };

    for (const surface of surfaces) opens[surface] = await openSurface(page, surface);

    return { firstRailRow, opens };
  } finally {
    await page.close();
  }
};

type Origins = { base: string; head: string };

export const measureStart = async (browser: Browser, origins: Origins, loads: number, stages?: readonly Stage[]): Promise<StartPair> => {
  const surfaces = stages === undefined ? SURFACES : SURFACES.filter(surface => stages.includes(surface));
  const context = await browser.newContext({ viewport: { width: 1512, height: 950 } });
  const empty = (): StartReadings => ({ firstRailRowMs: [], clickToLayoutMs: { pad: [], todo: [], changes: [] } });
  const pair: StartPair = { base: empty(), head: empty() };

  try {
    await context.addInitScript(PROBE);
    await measureLoad(context, origins.base, surfaces);
    await measureLoad(context, origins.head, surfaces);

    for (let load = 0; load < loads; load++) {
      for (const side of load % 2 === 0 ? (["base", "head"] as const) : (["head", "base"] as const)) {
        const { firstRailRow, opens } = await measureLoad(context, origins[side], surfaces);

        pair[side].firstRailRowMs.push(firstRailRow);

        for (const surface of surfaces) pair[side].clickToLayoutMs[surface].push(opens[surface]);
      }
    }
  } finally {
    await context.close();
  }

  return pair;
};
