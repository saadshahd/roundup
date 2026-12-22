import { afterAll, beforeAll, describe, expect, it } from "vitest";
import { chromePath, openPage } from "../testing/chromePage";
import type { ChromePage } from "../testing/chromePage";

const found = chromePath();

const run = found || process.env.CI ? describe : describe.skip;

let page: ChromePage;

beforeAll(async () => {
  if (!found) throw new Error("U3710 needs Chromium");
  page = await openPage(found);
}, 90_000);

afterAll(async () => { await page?.close(); });

type Point = { x: number; y: number };

const ALT = 1;

const rows = '.shelf [data-shelf-group="unassigned"] .todo-list .todo-row-button';

const setup = async () => {
  await page.scheme("dark");
  await page.load("/harness.html?view=workstreams&items=1&seed=selection", 1512, 950);
  await page.until(`() => Boolean(document.querySelector('.shelf-tabs [role=tab]')) && Boolean(document.querySelector('.rail-row[data-branch][aria-expanded]')) && Boolean(window.__fake)`);
  await page.call(`() => {
    const tab = document.querySelector('#shelf-tab-todos');
    if (tab.getAttribute('aria-expanded') !== 'true') tab.click();
  }`);
  await page.until(`() => Boolean(document.querySelector('.shelf [data-shelf-group="unassigned"] .shelf-group-control'))`);
  await page.call(`() => {
    document.querySelector('.shelf [data-shelf-group="unassigned"] .shelf-group-control')?.click();
  }`);
  await page.until(`() => document.querySelectorAll(".shelf .todo-list .todo-row-button").length > 2`);
  await page.call(`() => { window.__mark = window.__fake.app.calls.length; }`);
};

const ids = () => page.call<number[]>(`rows => [...document.querySelector('.shelf').querySelectorAll(rows)].map(b => Number(/#(\\d+)/.exec(b.getAttribute('aria-label'))[1]))`, rows);

const centre = (n: number) => page.call<Point>(`(rows, n) => {
  const b = document.querySelector('.shelf').querySelectorAll(rows)[n].getBoundingClientRect();
  return {x: b.left + 8, y: b.top + b.height / 2};
}`, rows, n);

type Call = { method: string; params: { id: number; before?: number; blockers?: number[] } };

const calls = () => page.call<Call[]>(`() => window.__fake.app.calls.slice(window.__mark).filter(c => c.method === 'todo.setBlockers' || c.method === 'todo.reorder')`);

const drag = async (from: Point, to: Point, release = true) => {
  await page.pointer("down", from.x, from.y);

  for (let step = 1; step <= 8; step++) await page.pointer("move", from.x + ((to.x - from.x) * step) / 8, from.y + ((to.y - from.y) * step) / 8);

  await page.call("() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(() => resolve(null))))");

  if (release) await page.pointer("up", to.x, to.y);
};

const treeStep = () => page.call<number>(`() => parseFloat(getComputedStyle(document.documentElement).getPropertyValue('--tree-step'))`);

const settled = () => page.until(`() => !document.querySelector("[data-dnd-dragging], [data-dnd-placeholder]")`);

run("u3710 dragging sideways sets depth and dragging vertically sets order", () => {
  it("u3709_shift_tab_keeps_focus_when_siblings_change_tree_order", async () => {
    await setup();
    const order = await ids();

    await page.call(`async order => {
      await window.__fake.app.rpc('todo.setBlockers', {id: order[1], blockers: [order[0]]});
      await window.__fake.app.rpc('todo.setBlockers', {id: order[2], blockers: [order[0]]});
    }`, order);
    await page.until(`() => document.querySelectorAll('.shelf .todo-list [aria-level="2"]').length === 2`);
    await page.call(`rows => document.querySelectorAll(rows)[1].focus()`, rows);
    await page.press("Tab", "Tab", 8);
    await page.until(`() => document.querySelectorAll('.shelf .todo-list [aria-level="2"]').length === 1`);
    expect(await page.call<number>(`() => Number(document.activeElement.closest('[data-todo]')?.dataset.todo)`)).toBe(order[1]);
  });

  const focusedTodo = () => page.call<number | null>(`() => document.activeElement.matches('.todo-row-button') ? Number(document.activeElement.closest('[data-todo]').dataset.todo) : null`);

  it("u3800c_a_pointer_nest_returns_focus_to_the_moved_row", async () => {
    await setup();
    const order = await ids();
    const second = await centre(1);

    await page.call(`rows => document.querySelectorAll(rows)[1].focus()`, rows);
    await drag(second, { x: second.x + await treeStep(), y: second.y });
    await page.until(`() => window.__fake.app.calls.slice(window.__mark).some(c => c.method === 'todo.setBlockers')`);
    await settled();
    expect(await focusedTodo()).toBe(order[1]);
  });

  it("u7276c_alt_right_nests_under_the_row_above", async () => {
    await setup();
    const order = await ids();

    await page.call(`rows => document.querySelectorAll(rows)[1].focus()`, rows);
    await page.press("ArrowRight", "ArrowRight", ALT);
    await page.until(`() => window.__fake.app.calls.slice(window.__mark).some(c => c.method === 'todo.setBlockers')`);
    await settled();
    expect(await calls()).toEqual([{ method: "todo.setBlockers", params: { id: order[1], blockers: [order[0]] } }]);
    expect(await focusedTodo()).toBe(order[1]);
  });

  it("u7276c_alt_left_unnests_after_the_parent", async () => {
    await setup();
    const order = await ids();

    await page.call(`async order => {
      await window.__fake.app.rpc('todo.setBlockers', {id: order[1], blockers: [order[0]]});
      window.__mark = window.__fake.app.calls.length;
    }`, order);
    await page.until(`() => Boolean(document.querySelector('.shelf .todo-list [aria-level="2"]'))`);
    await page.call(`id => document.querySelector('.shelf [data-todo="' + id + '"] .todo-row-button').focus()`, order[1]!);
    await page.press("ArrowLeft", "ArrowLeft", ALT);
    await page.until(`() => window.__fake.app.calls.slice(window.__mark).some(c => c.method === 'todo.setBlockers')`);
    await settled();
    expect((await calls())[0]).toEqual({ method: "todo.setBlockers", params: { id: order[1], blockers: [] } });
    expect(await focusedTodo()).toBe(order[1]);
  });

  it("u4710b_u3710_a_sideways_drag_calls_set_blockers_and_a_vertical_one_calls_reorder", async () => {
    await setup();

    const order = await ids();

    const extra = await page.call<number>(`async order => {
      const rpc = window.__fake.app.rpc;
      const extra = await rpc('todo.create', {title:'Other blocker',body:null,blockers:null,owner:{kind:'agent',id:'migrate',parent:null}});
      await rpc('todo.setBlockers', {id:order[1],blockers:[extra.id]});
      window.__retainedId = order[1];
      window.__mark = window.__fake.app.calls.length;
      return extra.id;
    }`, order);

    await page.until(`() => document.querySelector('.shelf [data-todo="' + window.__retainedId + '"] .todo-row-button').getAttribute('aria-label').toLowerCase().includes('blocked')`);
    await page.call(`async () => { await Promise.all(document.querySelector('.shelf [data-todo="' + window.__retainedId + '"]').getAnimations().map(animation => animation.finished)); }`);
    const second = await centre(1);

    await drag(second, { x: second.x + await treeStep(), y: second.y });
    await page.until(`() => window.__fake.app.calls.slice(window.__mark).some(c => c.method === 'todo.setBlockers')`);
    await settled();
    expect((await calls()).map((c) => c.method)).toEqual(["todo.setBlockers"]);
    expect((await calls())[0]!.params).toEqual({id:order[1],blockers:[order[0],extra]});

    await setup();
    const last = await centre(order.length - 1);
    const first = await centre(0);

    await drag(last, { x: last.x, y: first.y });
    await page.until(`() => window.__fake.app.calls.slice(window.__mark).some(c => c.method === 'todo.reorder')`);
    await settled();
    expect(await calls()).toEqual([{ method: "todo.reorder", params: { id: order[order.length - 1], before: order[0] } }]);
  }, 60_000);

  it("u4710b_u3710_a_drag_that_changes_both_sets_blockers_then_reorders", async () => {
    await setup();

    const order = await ids();
    const last = await centre(order.length - 1);
    const second = await centre(1);

    await drag(last, { x: second.x + await treeStep(), y: second.y });
    await page.until(`() => window.__fake.app.calls.slice(window.__mark).some(c => c.method === 'todo.reorder')`);
    await settled();

    const made = await calls();

    expect(made.map((c) => c.method)).toEqual(["todo.setBlockers", "todo.reorder"]);
    expect(made[0]!.params.id).toBe(order[order.length - 1]);
    expect(made[1]!.params).toEqual({ id: order[order.length - 1], before: order[1] });
  }, 60_000);

  it("u4710b_u3710_depth_is_bounded_by_the_row_above", async () => {
    await setup();

    const order = await ids();
    const first = await centre(0);

    await drag(first, { x: first.x + 8 * await treeStep(), y: first.y });
    await settled();
    expect(await calls()).toEqual([]);

    const second = await centre(1);

    await drag(second, { x: second.x + 8 * await treeStep(), y: second.y });
    await page.until(`() => window.__fake.app.calls.slice(window.__mark).some(c => c.method === 'todo.setBlockers')`);
    await settled();

    const made = await calls();

    expect(made).toHaveLength(1);
    expect(made[0]!.params.blockers?.[0]).toBe(order[0]);
  }, 60_000);

  it.each([1512, 1280])("u4710b_nearest_step_and_unnest_use_distance_at_%s", async width => {
    for (const fraction of [0.7, 0.8, -1]) {
      await setup();
      await page.resize(width, width === 1280 ? 820 : 950);
      const order = await ids();

      if (fraction < 0) {
        await page.call(`async order => {
          await window.__fake.app.rpc('todo.setBlockers', {id:order[1],blockers:[order[0]]});
          window.__mark = window.__fake.app.calls.length;
        }`, order);
        await page.until(`() => Boolean(document.querySelector('.shelf .todo-list [aria-level="2"]'))`);
      }

      const from = await centre(1);
      await drag(from, {x: from.x + fraction * await treeStep(), y: from.y});
      await settled();
      expect(await calls()).toEqual(fraction === 0.7 ? [] : [{method: "todo.setBlockers", params: {id: order[1], blockers: fraction < 0 ? [] : [order[0]]}}]);
    }
  }, 60_000);

  it("u4710b_u3710_a_pointer_can_nest_two_levels", async () => {
    await setup();
    const order = await ids();
    await page.call(`async order => {
      await window.__fake.app.rpc('todo.setBlockers', {id: order[1], blockers: [order[0]]});
      window.__mark = window.__fake.app.calls.length;
    }`, order);
    await page.until(`() => Boolean(document.querySelector('.shelf .todo-list [aria-level="2"]'))`);
    const edge = await centre(2);
    await drag(edge, { x: edge.x + 2 * await treeStep(), y: edge.y });
    await page.until(`() => window.__fake.app.calls.slice(window.__mark).some(c => c.method === 'todo.setBlockers')`);
    await settled();
    expect(await calls()).toEqual([{ method: "todo.setBlockers", params: { id: order[2], blockers: [order[1]] } }]);
  });

  it("u3800e_one_drag_from_the_rows_far_end_nests_two_levels", async () => {
    await setup();
    const order = await ids();
    await page.call(`async order => {
      await window.__fake.app.rpc('todo.setBlockers', {id: order[1], blockers: [order[0]]});
      window.__mark = window.__fake.app.calls.length;
    }`, order);
    await page.until(`() => Boolean(document.querySelector('.shelf .todo-list [aria-level="2"]'))`);

    const far = await page.call<{ from: Point; to: Point }>(`rows => {
      const row = document.querySelector('.shelf').querySelectorAll(rows)[2].getBoundingClientRect();
      const y = row.top + row.height / 2;

      return { from: { x: row.right - 1, y }, to: { x: innerWidth - 1, y } };
    }`, rows);

    await drag(far.from, far.to);
    await page.until(`() => window.__fake.app.calls.slice(window.__mark).some(c => c.method === 'todo.setBlockers')`);
    await settled();

    expect(await calls()).toEqual([{ method: "todo.setBlockers", params: { id: order[2], blockers: [order[1]] } }]);
  });

  it("u3711_a_refused_drop_shows_the_cause_and_changes_nothing", async () => {
    await setup();

    const order = await ids();
    const second = await centre(1);

    await page.call(`() => { window.__fake.failNext(-32003, 'todo would wait on itself', 'todo.setBlockers'); return true; }`);
    await drag(second, { x: second.x + 30, y: second.y });
    await page.until(`() => document.querySelector('[role=alert]') !== null`);
    await settled();
    expect(await page.call<string>(`() => document.querySelector('[role=alert]').textContent`)).toBe("todo would wait on itself");
    expect(await calls()).toEqual([]);
    expect(await ids()).toEqual(order);
  }, 60_000);

  it("u3710_escape_and_a_release_outside_call_nothing", async () => {
    await setup();

    const second = await centre(1);

    await drag(second, { x: second.x + 60, y: second.y }, false);
    await page.press("Escape", "Escape");
    await page.pointer("up", second.x + 60, second.y);
    await settled();
    expect(await calls()).toEqual([]);

    await setup();
    const first = await centre(0);
    const last = await centre((await ids()).length - 1);

    await drag(last, { x: last.x, y: first.y }, false);
    await page.pointer("move", 900, 10);
    await page.pointer("up", 900, 10);
    await settled();
    expect(await calls()).toEqual([]);
  }, 60_000);
});
