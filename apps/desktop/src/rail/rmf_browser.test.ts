import { afterAll, beforeAll, expect, it } from "vitest";
import { captureDir } from "../testing/captures";
import { openLane, type LaneBrowser } from "../todos/laneBrowser";

type Point = { x: number; y: number };

let lane: LaneBrowser;

beforeAll(async () => { lane = await openLane(1512, "dark", "rmf"); }, 180_000);

afterAll(async () => { await lane?.close(); }, 180_000);

const seed = (children: number) => lane.evaluate(`(async () => {
  const app = window.__fake.app;
  const mode = await app.rpc('agent.createMode', { name: 'Review changes', prompt: 'Review the current changes' });
  for (let index = 0; index < ${children}; index++) {
    await app.rpc('agent.spawn', { cwd: app.opened.project.path, parent: mode.id, name: 'reviewer-' + index, prompt: null, model: null, effort: null });
  }
  return mode.id;
})()`);

const centre = (selector: string) => lane.evaluate<Point>(`(() => { const el = document.querySelector(${JSON.stringify(selector)}); el.scrollIntoView({ block: "nearest" }); const b = el.getBoundingClientRect(); return { x: Math.round(b.left + b.width / 2), y: Math.round(b.top + b.height / 2) }; })()`);

const move = (point: Point) => lane.browser("mouse", "move", String(point.x), String(point.y));

const drag = async (from: string, to: string) => {
  const start = await centre(from);

  await move(start);
  await lane.browser("mouse", "down");
  await move({ x: start.x, y: start.y - 6 });
  await lane.until("!!document.querySelector('[data-dnd-placeholder]')");
  const end = await centre(to);

  await move({ x: end.x, y: end.y - 2 });
  await move({ x: end.x, y: end.y });
  await lane.browser("mouse", "up");
  await lane.until("!document.querySelector('[data-dnd-dragging], [data-dnd-placeholder]')");
};

it("rmf3_later_appearing_moves_modes_and_keeps_scroll_focus_and_selection", async () => {
  await lane.seedTodos([], false);
  await seed(2);
  await lane.until("!!document.querySelector('.rail-modes-mount .section-head')");
  await lane.evaluate("(() => { const scroll = document.querySelector('.rail-scroll'); scroll.scrollTop = 40; return true; })()");
  await lane.browser("click", ".rail-scroll .rail-row[data-id]:not([data-id^=fold])");
  const picked = await lane.evaluate<string>("document.querySelector('.rail-row[data-selected]').dataset.id");

  const before = await lane.evaluate<{ bottom: number; scroll: number; focus: string | undefined }>(`(() => ({
    bottom: document.querySelector('.rail-modes-mount').getBoundingClientRect().bottom,
    scroll: document.querySelector('.rail-scroll').scrollTop,
    focus: document.activeElement?.dataset?.id,
  }))()`);

  await lane.capture("RMF1", "later-absent");
  await lane.evaluate(`(async () => {
    const app = window.__fake.app;
    const saved = await app.rpc('rail.tree', null);
    const last = saved.filter(node => node.kind === 'agent' && node.parent === null).at(-1);
    app.handlers['rail.tree'] = () => saved.map(node => node.id === last.id ? { ...node, later: true } : node);
    window.__fake.emit({ actor: { kind: 'user', id: 'you', parent: null }, name: 'rail.changed' });
    return true;
  })()`);
  await lane.until("!!document.querySelector('.rail-later')");

  await lane.until(`(() => {
    const modes = document.querySelector('.rail-modes-mount').getBoundingClientRect();
    const later = document.querySelector('.rail-later-mount').getBoundingClientRect();
    return Math.abs(modes.bottom - later.top) < 1
      && Math.round(${before.bottom} - modes.bottom) === Math.round(later.height)
      && document.querySelector('.rail-scroll').scrollTop === ${before.scroll}
      && document.activeElement?.dataset?.id === ${JSON.stringify(before.focus ?? null)}
      && document.querySelector('.rail-row[data-selected]')?.dataset.id === ${JSON.stringify(picked)};
  })()`);
  await lane.capture("RMF1", "later-present");
}, 180_000);

it("rmf4_modes_rows_scroll_in_their_own_area_and_a_selected_mode_scrolls_into_view", async () => {
  await lane.seedTodos([], false);
  await seed(14);
  await lane.until("document.querySelectorAll('.rail-modes-mount .rail-row[data-id]').length >= 15");

  await lane.until(`(() => {
    const rows = document.querySelector('.rail-modes-mount .rail-section-rows');
    const probe = document.createElement('div');
    probe.style.height = 'calc(var(--space-6) * 6)';
    document.body.append(probe);
    const cap = probe.getBoundingClientRect().height;
    probe.remove();
    return !rows.contains(document.querySelector('.rail-modes-mount .section-head')) && getComputedStyle(rows).overflowY === 'auto' && rows.clientHeight <= cap && rows.scrollHeight > rows.clientHeight;
  })()`);
  await lane.capture("RMF1", "long-modes-open");

  await lane.browser("click", ".rail-modes-mount .rail-row[data-id]:not(.section-head)");
  await lane.browser("press", "End");
  await lane.until("(() => { const row = document.activeElement; const box = document.querySelector('.rail-modes-mount .rail-section-rows').getBoundingClientRect(); const at = row.getBoundingClientRect(); return row.closest('.rail-modes-mount') !== null && at.top >= box.top - 1 && at.bottom <= box.bottom + 1; })()");

  await lane.browser("click", ".rail-modes-mount .section-head");
  await lane.until("document.querySelector('.rail-modes-mount .section-head').getAttribute('aria-expanded') === 'false'");
  await lane.browser("press", "ArrowUp");
  await lane.until("document.querySelector('.rail-modes-mount .section-head').getAttribute('aria-expanded') === 'false' && document.querySelectorAll('.rail-modes-mount .rail-row[data-id]').length === 0");
  await lane.capture("RMF1", "modes-collapsed");
}, 180_000);

it("rmf5_dragging_an_agent_between_a_modes_children_and_the_list_moves_it", async () => {
  await lane.seedTodos([], false, "agents-10");
  const modeId = await seed(2);
  await lane.until("document.querySelectorAll('.rail-modes-mount .rail-row[data-id]').length === 3");

  const child = await lane.evaluate<string>(`[...document.querySelectorAll('.rail-modes-mount .rail-row[data-id]:not([data-id="${modeId}"])')].at(-1).dataset.id`);

  await lane.resetCalls();
  await drag(`.rail-modes-mount .rail-row[data-id="${child}"]`, `.rail-scroll .rail-row[data-id]:not([data-id^=fold])`);
  await lane.until(`(window.__fake.app.calls.filter(call => call.method === 'rail.move').length > 0)`);
  expect((await lane.calls("rail.move")).at(-1)?.params).toMatchObject({ id: child, parent: null });

  if (captureDir("RMF1")) await lane.capture("RMF1", "after-drag");
}, 180_000);
