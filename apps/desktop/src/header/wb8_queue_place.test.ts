import { afterAll, afterEach, beforeAll, describe, expect, it, vi } from "vitest";
import { chromePath, openPage } from "../testing/chromePage";
import type { ChromePage } from "../testing/chromePage";

const found = chromePath();

const run = found || process.env["CI"] ? describe : describe.skip;

type Box = { left: number; right: number; top: number; bottom: number };

let page: ChromePage;

beforeAll(async () => {
  if (!found) throw new Error("WB8 needs a Chrome binary: set CHROME_PATH");

  page = await openPage(found);
}, 90_000);

afterEach(async () => {
  await page.call(`() => localStorage.clear()`);
});

afterAll(async () => {
  await page?.close();
});

const boxOf = (selector: string) => page.call<Box>(`() => { const r = document.querySelector(${JSON.stringify(selector)}).getBoundingClientRect(); return { left: r.left, right: r.right, top: r.top, bottom: r.bottom }; }`);

const load = async (width: number) => {
  await page.scheme("dark");
  await page.load("/harness.html?view=workstreams&seed=tree-40", width, 820);
  await page.until(`() => Boolean(window.__fake) && document.querySelector(".shelf-slot .shelf-toggle") !== null`);
};

const settle = (selector: string) => page.until(`() => { const left = document.querySelector(${JSON.stringify(selector)}).getBoundingClientRect().left; const same = window.__wb8 === left; window.__wb8 = left; return same; }`);

const places = async () => {
  await settle(".next-slot");

  return { next: await boxOf(".next-slot"), button: await boxOf(".shelf-slot .shelf-toggle") };
};

const near = (a: Box, b: Box) => {
  for (const key of ["left", "right", "top", "bottom"] as const) expect(Math.abs(a[key] - b[key])).toBeLessThanOrEqual(1);
};

run("wb8 the queue's place", () => {
  vi.setConfig({ testTimeout: 60_000 });

  for (const width of [1280, 1512]) {
    it(`wb8_queue_and_button_keep_their_box_with_the_bench_open_and_closed_at_${width}`, async () => {
      await load(width);
      const before = await places();

      const state = await page.call<string>(`() => document.querySelector(".window").dataset.shelf`);

      await page.call(`() => document.querySelector(".shelf-slot .shelf-toggle").click()`);
      await page.until(`() => document.querySelector(".window").dataset.shelf !== ${JSON.stringify(state)}`);
      const toggled = await places();

      near(toggled.next, before.next);
      near(toggled.button, before.button);

      await page.call(`() => document.querySelector(".shelf-slot .shelf-toggle").click()`);
      const again = await places();

      near(again.next, before.next);
      near(again.button, before.button);
    });
  }

  for (const width of [1280, 900]) it(`wb8_a_notice_leaves_every_other_box_where_it_was_at_${width}`, async () => {
    await load(width);
    const before = await places();
    const tabs = await boxOf(".tabs-slot");

    await page.call(`() => { const slot = document.querySelector(".notice-slot"); const line = document.createElement("div"); line.className = "notice-line"; line.textContent = "Saved"; slot.append(line); }`);
    near(await boxOf(".next-slot"), before.next);
    near(await boxOf(".shelf-slot .shelf-toggle"), before.button);
    near(await boxOf(".tabs-slot"), tabs);
  });
});
