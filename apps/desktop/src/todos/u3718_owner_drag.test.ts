import { afterAll, beforeAll, describe, expect, it } from "vitest";
import { openLane } from "./laneBrowser";
import type { LaneBrowser } from "./laneBrowser";

type Point = { x: number; y: number };

const ROW = (id: number) => `.shelf [data-id="${id}"] .todo-row-button`;

const centre = (lane: LaneBrowser, selector: string) => lane.evaluate<Point>(`(() => { const el = document.querySelector(${JSON.stringify(selector)}); el.scrollIntoView({ block: "center" }); const b = el.getBoundingClientRect(); return { x: Math.round(b.left + b.width / 2), y: Math.round(b.top + b.height / 2) }; })()`);

const move = (lane: LaneBrowser, x: number, y: number) => lane.browser("mouse", "move", String(x), String(y));

const lift = async (lane: LaneBrowser, id: number) => {
  const from = await centre(lane, ROW(id));

  await move(lane, from.x, from.y);
  await lane.browser("mouse", "down");
  await move(lane, from.x, from.y - 6);
  await lane.until("!!document.querySelector('[data-dnd-placeholder]')");

  return from;
};

const SETTLED = "!document.querySelector('[data-dnd-dragging], [data-dnd-placeholder], [data-ending]') && document.querySelector('.shelf #todos-to-come .todo-list').getAnimations({ subtree: true }).length === 0";

describe("u3718 a Todo dragged to the Rail", () => {
  let lane: LaneBrowser;

  beforeAll(async () => { lane = await openLane(1512, "dark", "u3718", false, null); }, 180_000);

  afterAll(async () => { await lane?.close(); });

  it("u4710c_u3718_a_rail_drop_moves_home_and_keeps_the_owner", async () => {
    await lane.seedTodos(["first", "second", "third"]);

    const [one] = await lane.order();
    const owner = await lane.evaluate(`window.__fake.app.rpc('todo.list', null).then(todos => todos.find(todo => todo.id === ${one}).owner)`);
    const destination = await lane.evaluate<string>(`document.querySelector('.rail').querySelector('.rail-row[data-branch][aria-expanded]').dataset.id`);
    const from = await lift(lane, one!);
    const to = await centre(lane, `.rail-row[data-branch][aria-expanded]`);

    await move(lane, from.x, from.y - 40);
    await move(lane, to.x, to.y);
    await lane.browser("mouse", "up");
    await lane.until(`window.__fake.app.calls.some(call => call.method === 'todo.move')`);

    expect(await lane.calls("todo.move")).toEqual([{method:"todo.move",params:{id:one,home:destination}}]);
    expect(await lane.evaluate(`window.__fake.app.rpc('todo.list', null).then(todos => todos.find(todo => todo.id === ${one}).owner)`)).toEqual(owner);
    expect(await lane.calls("todo.assign")).toEqual([]);
    expect(await lane.calls("todo.setBlockers")).toEqual([]);
    expect(await lane.calls("todo.reorder")).toEqual([]);
  }, 120_000);

  it("u3720_esc_and_click_outside_close_and_restore_focus", async () => {
    await lane.seedTodos(["first", "second", "third"], true, "empty-project");

    const [one] = await lane.order();

    for (const close of [() => lane.browser("press", "Escape"), () => lane.browser("mouse", "move", "2", "2").then(() => lane.browser("mouse", "down")).then(() => lane.browser("mouse", "up"))]) {
      await lane.evaluate(`(() => { document.querySelector('.shelf [data-id="${one}"] .shelf-title').closest('button').focus(); return true; })()`);
      await lane.browser("press", "o");
      await lane.until(`!!document.querySelector('[role=menu]')`);
      await close();
      await lane.until(`!document.querySelector('[role=menu]')`);
      await lane.until(`document.activeElement.closest('[data-id="${one}"]') !== null`);
    }

    await lane.browser("click", ".shelf-add");
    await lane.until(`document.activeElement.matches('input, textarea')`);
    await lane.capture("shelf-owner", "new-todo-field");
    await lane.browser("press", "Escape");
  }, 120_000);
});

it("u3515c_todo_nesting_excludes_self_descendants_and_unchanged_placement", async () => {
  const lane = await openLane(1512, "dark", "u3515-nesting", false, null);

  try {
    await lane.seedTodos(["parent", "child", "grandchild", "sibling"], false, "empty-project");
    const [parent, child, grandchild, sibling] = await lane.order();
    await lane.evaluate(`(async () => {
      await window.__fake.app.rpc('todo.setBlockers', { id: ${child}, blockers: [${parent}] });
      await window.__fake.app.rpc('todo.setBlockers', { id: ${grandchild}, blockers: [${child}] });
      return true;
    })()`);
    await lane.until(`document.querySelector('.shelf [data-id="${grandchild}"]').closest('[role=treeitem]').getAttribute('aria-level') === '3'`);
    await lane.until(SETTLED);
    await lane.resetCalls();

    for (const target of [parent!, child!, grandchild!]) {
      const from = await centre(lane, ROW(parent!));
      const to = await centre(lane, ROW(target));
      const right = await lane.evaluate<number>("document.querySelector('.shelf #todos-to-come .todo-list').getBoundingClientRect().right - 24");
      await move(lane, from.x, from.y);
      await lane.browser("mouse", "down");
      await move(lane, from.x + 6, from.y);
      await lane.until("!!document.querySelector('[data-dnd-placeholder]')");
      await move(lane, Math.min(from.x + 100, right), to.y);
      await lane.browser("mouse", "up");
      await lane.until(SETTLED);
      expect((await lane.calls()).filter(call => ["todo.setBlockers", "todo.reorder", "todo.assign"].includes(call.method))).toEqual([]);
    }

    const from = await centre(lane, ROW(sibling!));
    const to = await centre(lane, ROW(parent!));
    await move(lane, from.x, from.y);
    await lane.until(`document.querySelector(${JSON.stringify(ROW(sibling!))}).contains(document.elementFromPoint(${from.x}, ${from.y}))`);
    await lane.browser("mouse", "down");
    await move(lane, from.x, from.y - 6);
    await lane.until("!!document.querySelector('[data-dnd-placeholder]')");
    await move(lane, from.x, to.y - 4);
    await lane.browser("mouse", "up");
    await lane.until(SETTLED);
    expect((await lane.calls()).filter(call => ["todo.setBlockers", "todo.reorder", "todo.assign"].includes(call.method))).toEqual([
      { method: "todo.reorder", params: { id: sibling, before: parent } },
    ]);
  } finally { await lane.close(); }
}, 90_000);
