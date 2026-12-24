// oxlint-disable anti-slop/no-new-web-assertions
import { afterAll, beforeAll, expect, it } from "vitest";
import { chromePath, openPage } from "../testing/chromePage";
import type { ChromePage } from "../testing/chromePage";

const found = chromePath();

const run = found || process.env.CI ? it : it.skip;

let page: ChromePage;

beforeAll(async () => {
  if (!found) throw new Error("ERW needs Chromium");
  page = await openPage(found);
}, 90_000);

afterAll(async () => { await page?.close(); }, 60_000);

type Boxes = { row: { top: number; height: number; left: number; width: number }; icon: { cx: number; cy: number }; name: { left: number; top: number; width: number }; glyph: number };

const load = async () => {
  await page.scheme("dark");
  await page.load("/harness.html?view=workstreams&items=1&tabs=1&seed=tree-40", 1512, 950);
  await page.until(`() => Boolean(window.__fake) && document.querySelectorAll('.rail-row .row-age').length > 3`);
};

const show = (state: string) => page.call(`async state => {
  const handlers = window.__fake.app.handlers;
  handlers.__tree ??= handlers["rail.tree"];
  handlers["rail.tree"] = async (...args) => [...(await handlers.__tree(...args)), { id: "ext:/jira", name: "jira", parent: null, order: 99, kind: "extension", state, health: null, panel: true }];
  window.__fake.app.emit({ name: "rail.changed", actor: { kind: "user", id: "user", parent: null } });
}`, state);

const boxes = `() => {
  const row = document.querySelector('.rail-row[data-extension]');
  const agent = document.querySelector('.rail-row:not([data-extension]) .row-state').getBoundingClientRect();
  const at = e => e.getBoundingClientRect();
  const icon = at(row.querySelector('.row-state svg'));
  const name = at(row.querySelector('.name'));
  const r = at(row);
  return { row: { top: r.top, height: r.height, left: r.left, width: r.width }, icon: { cx: icon.left + icon.width / 2, cy: icon.top + icon.height / 2 }, name: { left: name.left, top: name.top, width: name.width }, glyph: agent.left + agent.width / 2 };
}`;

const shown = async (state: string) => {
  await show(state);
  await page.until(`() => Boolean(document.querySelector('.rail-row[data-extension]'))`);

  return page.call<Boxes>(boxes);
};

run("erw1_the_icon_is_level_with_the_row_and_in_the_glyph_column", async () => {
  await load();

  const mark = await shown("running");

  expect(Math.abs(mark.icon.cy - (mark.row.top + mark.row.height / 2))).toBeLessThanOrEqual(1);
  expect(Math.abs(mark.icon.cx - mark.glyph)).toBeLessThanOrEqual(1);
}, 60_000);

run("erw3_the_state_moves_nothing", async () => {
  await load();

  const running = await shown("running");
  const stopped = await shown("stopped");

  const flat = (mark: Boxes) => [...Object.values(mark.row), ...Object.values(mark.name), ...Object.values(mark.icon)];
  const after = flat(stopped);

  flat(running).forEach((value, index) => expect(Math.abs(value - (after[index] ?? Number.NaN))).toBeLessThanOrEqual(1));
}, 60_000);
