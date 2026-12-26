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

const open = async (width: number, seed = "tree-40") => {
  await page.scheme("dark");
  await page.load(`/harness.html?view=workstreams&items=1&tabs=1&seed=${seed}`, 1512, 950);
  await page.until(`() => Boolean(window.__fake) && document.querySelectorAll('.rail-row .row-age').length > 3`);

  for (let i = 0; i < 6; i++) await page.call<void>(`() => { document.querySelectorAll('.rail-tree .rail-chevron[aria-expanded="false"]').forEach(b => b.click()); }`);

  if (seed === "tree-40") await page.until(`() => Boolean(document.querySelector('.rail-tree .pr-mark'))`);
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
  const slots = { more: 25, run: 49, pr: 85, todos: 109, count: 109, changes: 133, unread: 133 };
  const found = [];
  for (const row of document.querySelectorAll('.rail-tree .rail-row[data-id]')) {
    row.querySelectorAll('.action-slot').forEach(slot => {
      const name = slot.getAttribute('data-slot');
      if (slots[name] && slot.getBoundingClientRect().width > 0) found.push({ slot: name, want: slots[name], got: centre(slot) });
    });
  }
  return found;
}`;

for (const width of [440, 348, 288]) {
  run(`rrt1_the_name_keeps_its_width_in_every_state: ${width}`, async () => {
    await open(width);

    const rest = await page.call<{ left: number; width: number }>(nameBox);

    const same = (box: { left: number; width: number }) => {
      expect(Math.abs(box.width - rest.width)).toBeLessThanOrEqual(1);
      expect(Math.abs(box.left - rest.left)).toBeLessThanOrEqual(1);
    };

    const target = `[...document.querySelectorAll('.rail-tree .rail-row')].find(r => r.querySelector('.pr-mark'))`;
    const centre = await page.call<{ x: number; y: number }>(`() => { const b = ${target}.getBoundingClientRect(); return { x: b.left + 40, y: b.top + b.height / 2 }; }`);

    await page.hover(centre.x, centre.y);
    same(await page.call(nameBox));

    await page.call<void>(`() => ${target}.focus()`);
    same(await page.call(nameBox));

    await page.down(centre.x, centre.y);
    same(await page.call(nameBox));

    await page.release(centre.x, centre.y);
    same(await page.call(nameBox));

    await page.call<void>(`() => ${target}.click()`);
    same(await page.call(nameBox));

    await page.hover(1, 1);
    same(await page.call(nameBox));
  }, 60_000);

  run(`rrt4_each_mark_sits_in_its_column: ${width}`, async () => {
    await open(width);

    for (const seed of ["tree-40", "agents-10"]) {
      await open(width, seed);

      const read = await page.call<{ slot: string; want: number; got: number }[]>(columns);

      expect(read.some(each => each.slot === "pr") || seed === "agents-10").toBe(true);
      expect(new Set(read.map(each => each.slot)).size).toBeGreaterThan(seed === "tree-40" ? 4 : 2);

      for (const each of read) expect(Math.abs(each.got - each.want), `${seed} ${each.slot}`).toBeLessThanOrEqual(1);
    }
  }, 120_000);
}

run("rrt4_clear_done_shows_on_hover_beside_stop_and_moves_nothing", async () => {
  await open(288);

  const row = `.rail-row[data-id="auth"]`;
  const centre = (selector: string) => page.call<{ x: number; y: number }>(`(selector) => { const b = document.querySelector(selector).getBoundingClientRect(); return { x: b.left + b.width / 2, y: b.top + b.height / 2 }; }`, selector);

  const read = () => page.call<{ shown: boolean; centre: number; name: number }>(`(row) => {
    const icon = document.querySelector(row + ' .row-icons [aria-label="Clear done"]');
    const b = icon.getBoundingClientRect();
    return {
      shown: icon.checkVisibility({ opacityProperty: true, visibilityProperty: true }),
      centre: document.querySelector('.rail-tree').getBoundingClientRect().right - (b.left + b.right) / 2,
      name: document.querySelector(row + ' .name-group').getBoundingClientRect().right,
    };
  }`, row);

  await page.call<void>(`() => window.__fake.app.emit({ actor: { kind: "ext", id: "x", parent: null }, name: "agent.status", data: { id: "tokens", attempt: "1", status_revision: "99", status: { kind: "idle", label: "ready", since: Date.now(), finished: "1" } } })`);

  const agent = await centre('.rail-row[data-id="tokens"] .name');
  await page.click(agent.x, agent.y);
  await page.until(`() => Boolean(document.querySelector('${row} .row-icons [aria-label="Clear done"]'))`);
  await page.hover(1, 1);

  const rest = await read();
  expect(rest.shown).toBe(false);

  const name = await centre(`${row} .name`);
  await page.hover(name.x, name.y);
  await page.until(`() => document.querySelector('${row}').dataset.reveal === 'shown'`);

  const hovered = await read();
  expect(hovered.shown).toBe(true);
  expect(Math.abs(hovered.centre - 73)).toBeLessThanOrEqual(1);
  expect(Math.abs(hovered.name - rest.name)).toBeLessThanOrEqual(1);
}, 60_000);

run("rrt4_an_agent_without_a_pr_keeps_the_pr_slot", async () => {
  await open(348);

  const ends = await page.call<{ level: string; pr: boolean; end: number }[]>(`() => [...document.querySelectorAll('.rail-tree .rail-row[data-id]')].filter(r => r.querySelector('.action-slot[data-slot="pr"]')).map(r => ({ level: r.getAttribute('aria-level') ?? r.style.getPropertyValue('--depth'), pr: Boolean(r.querySelector('.pr-mark')), end: Math.round(r.querySelector('.name-group').getBoundingClientRect().right) }))`);

  expect(ends.some(each => each.pr)).toBe(true);
  expect(ends.some(each => !each.pr)).toBe(true);

  for (const each of ends) expect(Math.abs(each.end - (ends.find(other => other.level === each.level)?.end ?? NaN)), JSON.stringify(each)).toBeLessThanOrEqual(1);
}, 60_000);

run("rrt5_clearing_the_dot_moves_nothing", async () => {
  await open(348, "agents-10");

  await page.call<void>(`() => {
    const rows = [...document.querySelectorAll('.rail-tree .rail-row[data-id]')];
    const id = rows[rows.length - 1].getAttribute('data-id');
    window.__fake.app.emit({ actor: { kind: "ext", id: "x", parent: null }, name: "agent.status", data: { id, attempt: "1", status_revision: "99", status: { kind: "idle", label: "idle", since: Date.now(), finished: "5" } } });
  }`);
  await page.until(`() => Boolean(document.querySelector('.rail-tree .unread-dot'))`);

  const moved = await page.call<number>(`() => {
    const row = [...document.querySelectorAll('.rail-tree .rail-row')].find(r => r.querySelector('.unread-dot'));
    if (!row) return -1;
    const before = row.querySelector('.name-group').getBoundingClientRect();
    row.click();
    const after = row.querySelector('.name-group').getBoundingClientRect();
    return Math.abs(after.width - before.width) + Math.abs(after.left - before.left);
  }`);

  expect(moved).toBeGreaterThanOrEqual(0);
  expect(moved).toBeLessThanOrEqual(1);
}, 60_000);
