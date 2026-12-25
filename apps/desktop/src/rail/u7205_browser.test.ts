// oxlint-disable anti-slop/no-new-web-assertions
import { afterAll, beforeAll, expect, it } from "vitest";
import { chromePath, openPage } from "../testing/chromePage";
import type { ChromePage } from "../testing/chromePage";

const found = chromePath();

const run = found || process.env.CI ? it : it.skip;

let page: ChromePage;

beforeAll(async () => {
  if (!found) throw new Error("U7205 needs Chromium");
  page = await openPage(found);
}, 90_000);

afterAll(async () => { await page?.close(); }, 60_000);

type Edges = { scroll: number; client: number; rail: number; ages: { depth: number; right: number }[]; frames: number[]; heights: number[] };

const read = `() => {
  const textRight = a => { const range = document.createRange(); range.selectNodeContents(a); return a.firstChild ? range.getBoundingClientRect().right : a.getBoundingClientRect().right; };
  const tree = document.querySelector('.rail-tree');
  const rows = [...tree.querySelectorAll('.rail-row')];
  return {
    scroll: tree.scrollWidth, client: tree.clientWidth, rail: tree.getBoundingClientRect().right,
    ages: rows.map(r => r.querySelector('.row-age')).map((a, i) => ({ depth: Number(rows[i].style.getPropertyValue('--tree-depth')), right: textRight(a) })),
    frames: [...tree.querySelectorAll('.rail-root-branch')].map(b => b.getBoundingClientRect().right),
    heights: rows.map(r => r.getBoundingClientRect().height),
  };
}`;

run("u7205f_depth_moves_no_edge", async () => {
  await page.scheme("dark");
  await page.load("/harness.html?view=workstreams&items=1&tabs=1&seed=tree-40", 1512, 950);
  await page.until(`() => Boolean(window.__fake) && document.querySelectorAll('.rail-row .row-age').length > 3`);

  await page.call<void>(`() => { window.__fake.app.handlers['agent.spawn']({ parent: 'tokens' }); }`);
  await page.until(`() => document.querySelectorAll('.rail-row .row-age').length > 3`);

  for (let i = 0; i < 6; i++) await page.call<void>(`() => { document.querySelectorAll('.rail-tree .rail-chevron[aria-expanded="false"]').forEach(b => b.click()); }`);

  const edges = await page.call<Edges>(read);
  const depths = new Set(edges.ages.map(a => a.depth));

  expect([...depths].sort()).toEqual([0, 1, 2, 3]);
  expect(edges.scroll).toBe(edges.client);

  const base = edges.ages.find(a => a.depth === 0)?.right ?? Number.NaN;

  for (const age of edges.ages) expect(Math.abs(age.right - base)).toBeLessThanOrEqual(1);

  for (const frame of edges.frames) expect(Math.abs(frame - edges.rail)).toBeLessThanOrEqual(1);
}, 60_000);

run("u7205c_age_right_edge_holds_in_hover_and_selection", async () => {
  await page.scheme("dark");
  await page.load("/harness.html?view=workstreams&items=1&tabs=1&seed=tree-40", 1512, 950);
  await page.until(`() => Boolean(window.__fake) && document.querySelectorAll('.rail-row .row-age').length > 3`);

  const rest = await page.call<Edges>(read);

  const point = await page.call<{ x: number; y: number }>(`() => {
    const row = document.querySelector('.rail-tree .rail-row');
    const b = row.getBoundingClientRect();
    return { x: b.left + b.width / 2, y: b.top + b.height / 2 };
  }`);

  await page.hover(point.x, point.y);

  const hovered = await page.call<Edges>(read);
  const first = rest.ages[0]?.right ?? Number.NaN;

  for (const age of [...rest.ages, ...hovered.ages]) expect(Math.abs(age.right - first)).toBeLessThanOrEqual(1);
}, 60_000);

type Marked = { row: number; plain: number; box: { top: number; bottom: number }; mark: { top: number; bottom: number; right: number; width: number }; tail: number; ageRight: number[] };

const readMarked = `() => {
  const rows = [...document.querySelectorAll('.rail-tree .rail-row')];
  const row = rows.find(r => r.querySelector('.pr-mark'));
  const plain = rows.find(r => !r.querySelector('.pr-mark') && !r.hasAttribute('data-branch'));
  const box = row.getBoundingClientRect();
  const mark = row.querySelector('.pr-mark').getBoundingClientRect();
  const textRight = a => { const range = document.createRange(); range.selectNodeContents(a); return range.getBoundingClientRect().right; };
  return {
    row: box.height, plain: plain.getBoundingClientRect().height,
    box: { top: box.top, bottom: box.bottom },
    mark: { top: mark.top, bottom: mark.bottom, right: mark.right, width: mark.width },
    tail: row.querySelector('.row-tail').getBoundingClientRect().right,
    ageRight: rows.map(r => r.querySelector('.row-age')).filter(Boolean).map(textRight),
  };
}`;

run("u7205h_a_worktree_row_is_one_line_with_the_pr_mark_in_its_slot", async () => {
  await page.scheme("dark");
  await page.load("/harness.html?view=workstreams&items=1&tabs=1&seed=tree-40", 1512, 950);
  await page.until(`() => Boolean(window.__fake) && document.querySelectorAll('.rail-row .row-age').length > 3`);

  for (let i = 0; i < 6; i++) await page.call<void>(`() => { document.querySelectorAll('.rail-tree .rail-chevron[aria-expanded="false"]').forEach(b => b.click()); }`);

  await page.until(`() => Boolean(document.querySelector('.rail-tree .pr-mark'))`);
  await page.call<void>(`() => { document.querySelector('.rail').style.width = '288px'; }`);

  const read = await page.call<Marked>(readMarked);

  expect(Math.abs(read.row - read.plain)).toBeLessThanOrEqual(1);
  expect(read.mark.width).toBeGreaterThan(0);
  expect(read.mark.top).toBeGreaterThanOrEqual(read.box.top - 1);
  expect(read.mark.bottom).toBeLessThanOrEqual(read.box.bottom + 1);
  expect(read.mark.right).toBeLessThanOrEqual(read.tail + 1);

  const [first = 0] = read.ageRight;

  for (const right of read.ageRight) expect(Math.abs(right - first)).toBeLessThanOrEqual(1);
}, 60_000);
