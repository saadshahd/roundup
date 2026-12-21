// oxlint-disable anti-slop/no-new-web-assertions
import { afterAll, beforeAll, expect, it } from "vitest";
import { chromePath, openPage } from "../testing/chromePage";
import type { ChromePage } from "../testing/chromePage";

const found = chromePath();

const run = found || process.env.CI ? it : it.skip;

let page: ChromePage;

beforeAll(async () => {
  if (!found) throw new Error("AF2 needs Chromium");
  page = await openPage(found);
}, 90_000);

afterAll(async () => { await page?.close(); }, 60_000);

const names = `() => [...document.querySelectorAll('.rail-tree .rail-row .name')].map(n => n.getBoundingClientRect().left)`;

run("af2_the_mark_slot_is_the_same_on_every_row", async () => {
  await page.scheme("dark");
  await page.load("/harness.html?view=workstreams&items=1&tabs=1&seed=agents-10", 1512, 950);
  await page.until(`() => Boolean(window.__fake) && document.querySelectorAll('.rail-row .row-age').length > 3`);

  const before = await page.call<number[]>(names);

  await page.call(`() => {
    const app = window.__fake.app;
    const tree = app.handlers['rail.tree'];
    const rows = [...document.querySelectorAll('.rail-tree .rail-row')].map(r => r.getAttribute('data-id'));
    const drafted = new Set(rows.filter((_, i) => i % 2 === 1));
    app.handlers['rail.tree'] = params => tree(params).map(node => drafted.has(node.id) ? { ...node, feedback_drafts: [...drafted].indexOf(node.id) % 2 === 0 ? 9 : 10 } : node);
    app.emit({ actor: { kind: 'user', id: 'you', parent: null }, name: 'feedback.drafted', data: { agent: [...drafted][0], drafts: ['d1'] } });
    return true;
  }`);
  await page.until(`() => document.querySelectorAll('.rail-row [data-slot="report"] button').length > 0`);

  const after = await page.call<number[]>(names);

  expect(after.length).toBe(before.length);
  expect(after.length).toBeGreaterThan(3);

  for (const [index, left] of after.entries()) expect(Math.abs(left - (before[index] ?? Number.NaN))).toBeLessThanOrEqual(1);
}, 60_000);
