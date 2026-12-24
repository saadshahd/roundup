// oxlint-disable anti-slop/no-new-web-assertions
import { afterAll, beforeAll, expect, it } from "vitest";
import { chromePath, openPage } from "../testing/chromePage";
import type { ChromePage } from "../testing/chromePage";

const found = chromePath();

const run = found || process.env.CI ? it : it.skip;

let page: ChromePage;

beforeAll(async () => {
  if (!found) throw new Error("RRT needs Chromium");
  page = await openPage(found);
}, 90_000);

afterAll(async () => { await page?.close(); }, 60_000);

const open = async (width: number) => {
  await page.scheme("dark");
  await page.load("/harness.html?view=workstreams&items=1&tabs=1&seed=tree-40", 1512, 950);
  await page.until(`() => Boolean(window.__fake) && document.querySelectorAll('.rail-row .row-age').length > 3`);

  for (let i = 0; i < 6; i++) await page.call<void>(`() => { document.querySelectorAll('.rail-tree .rail-chevron[aria-expanded="false"]').forEach(b => b.click()); }`);

  await page.until(`() => Boolean(document.querySelector('.rail-tree .pr-mark'))`);
  await page.call<void>(`() => { document.querySelector('.rail').style.width = '${width}px'; }`);
};

const nameBox = `() => {
  const row = [...document.querySelectorAll('.rail-tree .rail-row')].find(r => r.querySelector('.pr-mark'));
  const b = row.querySelector('.name-group').getBoundingClientRect();
  return { left: b.left, width: b.width };
}`;

const columns = `() => {
  const rail = document.querySelector('.rail-tree').getBoundingClientRect().right;
  const centre = el => { const b = el.getBoundingClientRect(); return rail - (b.left + b.right) / 2; };
  const row = [...document.querySelectorAll('.rail-tree .rail-row')].find(r => r.querySelector('.pr-mark'));
  return { pr: centre(row.querySelector('.pr-mark')), ends: [...document.querySelectorAll('.rail-tree .rail-row[data-id] .name-group')].length };
}`;

for (const width of [440, 348, 288]) {
  run(`rrt1_the_name_keeps_its_width_in_every_state: ${width}`, async () => {
    await open(width);

    const rest = await page.call<{ left: number; width: number }>(nameBox);

    await page.call<void>(`() => { const row = [...document.querySelectorAll('.rail-tree .rail-row')].find(r => r.querySelector('.pr-mark')); row.focus(); row.click(); }`);

    const after = await page.call<{ left: number; width: number }>(nameBox);

    expect(Math.abs(after.width - rest.width)).toBeLessThanOrEqual(1);
    expect(Math.abs(after.left - rest.left)).toBeLessThanOrEqual(1);
  }, 60_000);

  run(`rrt4_each_mark_sits_in_its_column: ${width}`, async () => {
    await open(width);

    const read = await page.call<{ pr: number }>(columns);

    expect(Math.abs(read.pr - 85)).toBeLessThanOrEqual(1);
  }, 60_000);
}

run("rrt5_clearing_the_dot_moves_nothing", async () => {
  await open(348);

  const moved = await page.call<number>(`() => {
    const row = [...document.querySelectorAll('.rail-tree .rail-row')].find(r => r.querySelector('.unread-dot'));
    if (!row) return 0;
    const before = row.querySelector('.name-group').getBoundingClientRect();
    row.click();
    const after = row.querySelector('.name-group').getBoundingClientRect();
    return Math.abs(after.width - before.width) + Math.abs(after.left - before.left);
  }`);

  expect(moved).toBeLessThanOrEqual(1);
}, 60_000);
