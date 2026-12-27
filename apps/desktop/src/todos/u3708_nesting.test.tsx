import { createMemo, createRoot, createSignal, flush } from "solid-js";
import { treeRows, rowTopology, planDrop } from "./todoView";
import { createDependencyGroups, groupFacts, type DependencyGroupRetention } from "./dependencyGroups";
import { cleanup, fireEvent, screen, waitFor, within } from "@solidjs/testing-library";
import { afterEach, describe, expect, it } from "vitest";
import { RpcError } from "../app/seam";
import { notice } from "../testing/notices";
import { mountTodos, todo, todoCallsTo as callsTo, todoEvent, todoRowOf as rowOf } from "./testHarness";

afterEach(cleanup);

const levelOf = (id: number) => Number(rowOf(id).closest("[role=treeitem]")?.getAttribute("aria-level"));

const TODO_ROWS = '[role=tree][aria-label="Todos"] [role=treeitem][data-level]';

const ids = () => [...document.querySelectorAll<HTMLElement>(TODO_ROWS)].map((row) => Number(row.dataset.id));

const buttonOf = (id: number) => within(rowOf(id)).getByRole<HTMLButtonElement>("button", { name: new RegExp(`^(Idle|Blocked|Done) #${id}\\b`) });

describe("u3708 the Todos list is a tree drawn from blockers", () => {
  it("u3708_depth_is_read_from_the_first_blocker", async () => {
    await mountTodos([
      todo(1), todo(2, { blocked: true, blockers: [1] }), todo(3, { blocked: true, blockers: [2] }),
      todo(4, { blocked: true, blockers: [99] }),
    ]);
    await screen.findAllByRole("treeitem");

    expect(ids()).toEqual([1, 2, 3, 4]);
    expect([1, 2, 3, 4].map(levelOf)).toEqual([1, 2, 3, 1]);
    expect(within(rowOf(2)).getByRole("img", { name: "Blocked" })).toBeTruthy();
  });



  it("u3708_the_list_is_a_tree_of_treeitems_with_levels", async () => {
    await mountTodos([todo(1), todo(2, { blocked: true, blockers: [1] })]);
    await screen.findAllByRole("treeitem");
    const tree = document.querySelector<HTMLElement>("#todos-to-come [role=tree]")!;
    const items = [...document.querySelectorAll<HTMLElement>(TODO_ROWS)];

    expect(tree.getAttribute("aria-label")).toBe("Todos");
    expect(items.every((item) => item.closest("[role=tree]") === tree)).toBe(true);

    expect(within(tree).getAllByRole("treeitem")).toHaveLength(2);
    expect(items.map((item) => item.closest("[role=treeitem]")?.getAttribute("aria-level"))).toEqual(["1", "2"]);
    expect(screen.getByRole("button", { name: "Toggle todo 1 group" }).getAttribute("aria-expanded")).toBe("true");
  });
});

describe("u3709 Tab nests a row and shift Tab un-nests it", () => {
  it("u3709_tab_nests_under_the_row_above_and_calls_set_blockers_once", async () => {
    const { app, store } = await mountTodos([todo(1), todo(2, { blocked: true, blockers: [7] }), todo(7, { done: true })]);

    await screen.findAllByRole("treeitem");
    buttonOf(2).focus();
    fireEvent.keyDown(buttonOf(2), { key: "Tab" });

    await waitFor(() => expect(callsTo(app, "todo.setBlockers")).toEqual([{ method: "todo.setBlockers", params: { id: 2, blockers: [1, 7] } }]));
    app.emit(todoEvent("todo.updated", store.todos[1]!));
    await waitFor(() => expect(levelOf(2)).toBe(2));
    expect(document.activeElement).toBe(buttonOf(2));
  });

  it("u3709_shift_tab_removes_the_first_blocker", async () => {
    const { app, store } = await mountTodos([todo(1), todo(2, { blocked: true, blockers: [1] }), todo(3, { blocked: true, blockers: [1] })]);

    await screen.findAllByRole("treeitem");
    buttonOf(2).focus();
    fireEvent.keyDown(buttonOf(2), { key: "Tab", shiftKey: true });

    await waitFor(() => expect(callsTo(app, "todo.setBlockers")).toEqual([{ method: "todo.setBlockers", params: { id: 2, blockers: [] } }]));
    app.emit(todoEvent("todo.updated", store.todos[1]!));
    await waitFor(() => expect(levelOf(2)).toBe(1));
  });

  it("u3709_tab_elsewhere_moves_focus_as_before", async () => {
    const { app } = await mountTodos([todo(1), todo(2)]);

    await screen.findAllByRole("treeitem");
    buttonOf(1).focus();
    expect(fireEvent.keyDown(buttonOf(1), { key: "Tab" })).toBe(true);
    expect(fireEvent.keyDown(buttonOf(1), { key: "Tab", shiftKey: true })).toBe(true);
    flush();
    expect(callsTo(app, "todo.setBlockers")).toEqual([]);
  });
});

describe("u3711 a move that would make a cycle is refused and says why", () => {
  it("u3711_a_refused_move_returns_the_row_and_shows_the_cause", async () => {
    const { app, store } = await mountTodos([todo(1), todo(2)]);
    const refusal = new RpcError(-32003, "todo 1 would wait on itself through todo 2");

    app.handlers["todo.setBlockers"] = () => { throw refusal; };

    await screen.findAllByRole("treeitem");
    buttonOf(2).focus();
    fireEvent.keyDown(buttonOf(2), { key: "Tab" });

    await waitFor(() => expect(notice("alert").textContent).toBe(refusal.message));
    expect(ids()).toEqual([1, 2]);
    expect(document.activeElement).toBe(buttonOf(2));

    fireEvent.click(document.body);
    expect(notice("alert")).toBeTruthy();
    store.todos = store.todos.map((item) => item.id === 1 ? { ...item, title: "renamed" } : item);
    app.emit(todoEvent("todo.updated", store.todos[0]!));
    await waitFor(() => { if (buttonOf(1).textContent !== "renamed") throw new Error("Row has not been renamed"); });
    expect(notice("alert").textContent).toBe(refusal.message);
  });

  it("u3515c_nesting_excludes_transitive_cycles_before_mutation", async () => {
    const { app } = await mountTodos([todo(1, { blockers: [3] }), todo(2), todo(3, { blockers: [2] })]);
    await screen.findAllByRole("treeitem");
    buttonOf(2).focus();
    fireEvent.keyDown(buttonOf(2), { key: "Tab" });
    expect(callsTo(app, "todo.setBlockers")).toEqual([]);
  });
});

describe("u3809 dependency groups retain their members", () => {
  it("u3809_disclosure_toggles_only_its_inert_contents (u3809_closed_groups_preserve_focus_and_done_rows_are_not_duplicated)", async () => {
    const mounted = await mountTodos([todo(1), todo(2, { blockers: [1] }), todo(3, { done: true, blockers: [1] })]);
    const disclosure = await screen.findByRole("button", { name: "Toggle todo 1 group" });
    within(rowOf(2)).getByRole("checkbox").focus();
    fireEvent.click(disclosure);
    await waitFor(() => expect(disclosure.getAttribute("aria-expanded")).toBe("false"));
    expect(document.activeElement).toBe(disclosure);
    expect(screen.queryByRole("checkbox", { name: "Complete todo 2" })).toBeNull();
    expect(callsTo(mounted.app, "todo.complete")).toHaveLength(0);
    fireEvent.click(disclosure);
    expect(await screen.findByRole("checkbox", { name: "Complete todo 2" })).toBeTruthy();
    expect(document.querySelectorAll('[data-todo="3"]')).toHaveLength(0);
  });
});


it("u3810_locked_ticks_keep_the_same_calls_refetch_and_failure", async () => {
  const mounted = await mountTodos([todo(1), todo(2, { blockers: [1], blocked: true })]);
  const tick = await screen.findByRole<HTMLInputElement>("checkbox", { name: "Complete todo 2" });
  tick.focus();
  mounted.app.handlers["todo.complete"] = () => { throw new RpcError(-32003, "completion refused; retry"); };

  fireEvent.click(tick);
  await waitFor(() => notice("alert"));
  expect(tick.checked).toBe(false);
  expect(document.activeElement).toBe(tick);
  expect(callsTo(mounted.app, "todo.complete")).toEqual([{ method: "todo.complete", params: { id: 2 } }]);
  expect(callsTo(mounted.app, "todo.setBlockers")).toHaveLength(0);
});

const retainedSlots = <T,>(value: T, payloads: ReadonlySet<object>): number => {
  const pending: unknown[] = [value];
  const seen = new Set<object>();
  let slots = 0;

  while (pending.length) {
    const next = pending.pop();

    if (!(next instanceof Object) || payloads.has(next) || seen.has(next)) continue;
    seen.add(next);
    const values = next instanceof Map ? [...next].flat() : next instanceof Set ? [...next] : Object.values(next);
    slots += values.length;
    pending.push(...values);
  }

  return slots;
};

it("u5644a_chain_retains_linear_topology_and_group_facts", () => {
  let inspections = 0;

  const observed = <T extends object>(value: T): T => new Proxy(value, { get(target, key) {
    inspections++;

    // SAFETY: this observer forwards the Proxy's property key unchanged to its own target.
    return target[key as keyof T];
  } });

  const all = Array.from({ length: 2000 }, (_, at) => observed(todo(at + 1, { blockers: observed(at ? [at] : []), done: at < 1999 })));
  let retained: DependencyGroupRetention | null = null;

  const { setList, list, rows, groups, dispose } = createRoot(dispose => {
    const [list, setList] = createSignal(all);
    const rows = createMemo(() => observed(treeRows(list()).map(observed)));

    const groups = createDependencyGroups({ project: {}, key: () => "one",
      loaded: () => true, rows, playing: () => false, reduced: () => true, shown: () => true, group: () => "one", focusAfterClose: () => {}, observe: value => { retained = value; } });

    return { setList, list, rows, groups, dispose };
  });

  flush();

  const check = () => {
    const topology = rowTopology(rows());
    expect(topology.rows).toHaveLength(2000);
    expect(topology.parent.slice(0, 4)).toEqual([null, 0, 1, 2]);
    expect(topology.end.every(end => end === 2000)).toBe(true);
    expect(groups.groups().size).toBe(1999);
    expect([...groups.groups().values()].every(group => !Array.isArray(group) && group.start < group.end)).toBe(true);
    expect(retainedSlots({ retained, topology }, new Set([...all, ...list()]))).toBeLessThanOrEqual(64 * all.length);
  };

  expect(inspections).toBeLessThanOrEqual(64 * (2000 + 1999));
  check();
  const next = all.map(item => item.id === 2000 ? observed({ ...item, done: true }) : item);
  inspections = 0;
  setList(next);
  flush();
  expect(inspections).toBeLessThanOrEqual(64 * (2000 + 1999));
  check();
  expect(groups.groups().get(1999)?.done).toBe(1);
  expect(groups.expanded(1999)).toBe(false);
  dispose();
});

it.each(["chain", "wide"])("u5644a_chain_and_wide_tree_build_without_repeated_scans %s", branching => {
  let inspections = 0;

  const observed = <T extends object>(value: T): T => new Proxy(value, { get(target, key) {
    inspections++;

    // SAFETY: this observer forwards the Proxy's property key unchanged to its own target.
    return target[key as keyof T];
  } });

  const all = Array.from({ length: 2000 }, (_, at) => observed(todo(at + 1, { blockers: observed(at ? [branching === "chain" ? at : 1] : []) })));
  const rows = observed(treeRows(observed(all)).map(observed));
  const topology = rowTopology(rows);
  const groups = groupFacts(topology);

  for (const row of rows) topology.children(row.todo.id);
  expect(topology.children(null)).toHaveLength(1);
  expect(groups.get(1)?.total).toBe(1999);
  expect(inspections).toBeLessThanOrEqual(64 * (2000 + 1999));
});

it.each([
  { name: "chain and secondary blockers", list: [todo(3, { blockers: [2, 1] }), todo(1), todo(2, { blockers: [1] })], triples: [[1, null, 1], [2, 1, 2], [3, 2, 3]], children: [[1], [2], [3], []] },
  { name: "wide with done members", list: [todo(3, { blockers: [1], done: true }), todo(1, { done: true }), todo(2, { blockers: [1] })], triples: [[1, null, 1], [3, 1, 2], [2, 1, 2]], children: [[1], [3, 2], [], []] },
  { name: "missing self and multiple roots", list: [todo(3, { blockers: [3, 99] }), todo(2), todo(1, { blockers: [99, 2] })], triples: [[3, null, 1], [2, null, 1], [1, 2, 2]], children: [[3, 2], [], [1], []] },
  { name: "rootless cycle and downstream fallback", list: [todo(3, { blockers: [2] }), todo(2, { blockers: [1] }), todo(1, { blockers: [2] }), todo(4)], triples: [[4, null, 1], [3, null, 1], [2, null, 1], [1, null, 1]], children: [[4, 3, 2, 1], [], [], [], []] },
])("u5644a_topology_preserves_order_membership_and_cycle_fallback $name", ({ list, triples, children }) => {
  const rows = treeRows(list);
  const topology = rowTopology(rows);
  expect(rows.map(row => [row.todo.id, row.parent, row.level])).toEqual(triples);
  expect([null, ...rows.map(row => row.todo.id)].map(id => topology.children(id).map(row => row.todo.id))).toEqual(children);
  expect(topology.parent.map(at => at == null ? null : rows[at]!.todo.id)).toEqual(rows.map(row => row.parent));
  rows.forEach((row, at) => expect(rows.slice(at + 1, topology.end[at]).every(child => child.level > row.level)).toBe(true));
});

it.each([
  { list: [todo(1), todo(2, { blockers: [1] }), todo(3, { blockers: [2] })], before: [[1, 2, 0], [2, 1, 0]], after: [[1, 2, 1], [2, 1, 1]] },
  { list: [todo(1), todo(2, { blockers: [1], done: true }), todo(3, { blockers: [1] })], before: [[1, 2, 1]], after: [[1, 2, 2]] },
  { list: [todo(1, { blockers: [2] }), todo(2, { blockers: [1] }), todo(3, { blockers: [99] })], before: [], after: [] },
])("u5644b_group_transitions_match_current_facts %#", ({ list, before, after }) => {
  const { setAll, groups, dispose } = createRoot(dispose => {
    const [all, setAll] = createSignal(list);

    const groups = createDependencyGroups({ project: {}, key: () => "one",
      loaded: () => true, rows: () => treeRows(all()), playing: () => false, reduced: () => true, shown: () => true, group: () => "one", focusAfterClose: () => {} });

    return { setAll, groups, dispose };
  });

  flush();

  const facts = () => [...groups.groups()].map(([id, group]) => [id, group.total, group.done]);
  expect(facts()).toEqual(before);
  setAll(list.map(item => item.id === 3 ? { ...item, done: true } : item));
  flush();
  expect(facts()).toEqual(after);
  expect([...groups.groups().keys()].map(id => [groups.expanded(id), groups.visible(id)])).toEqual(after.map(([, total, done]) => [total !== done, true]));
  setAll(list);
  flush();
  expect(facts()).toEqual(before);
  dispose();
});

it("u5644a_drop_plans_preserve_descendants_and_order", () => {
  const all = [todo(1), todo(2, { blockers: [1] }), todo(3, { blockers: [2] }), todo(4), todo(5)];
  const rows = treeRows(all);
  expect(planDrop(rows, all, all, 1, 3, 0)).toEqual({});
  expect(planDrop(rows, all, all, 2, 4, 0)).toEqual({ blockers: [4], before: 5 });
  expect(planDrop(rows, all, all, 2, null, 1)).toEqual({ blockers: [] });
});

it("u5644b_refetch_and_disclosure_keep_the_todo_draft", async () => {
  const mounted = await mountTodos([todo(1), todo(2, { blockers: [1] })]);
  const disclosure = await screen.findByRole("button", { name: "Toggle todo 1 group" });
  fireEvent.click(screen.getByRole("button", { name: "Add Todo: Overview" }));
  const field = screen.getByRole<HTMLInputElement>("textbox", { name: "New Todo title" });
  fireEvent.input(field, { target: { value: "  exact é 🧪 日本語  " } });
  fireEvent.click(disclosure);
  await waitFor(() => expect(disclosure.getAttribute("aria-expanded")).toBe("false"));
  mounted.store.todos = [todo(1, { done: true }), todo(2, { blockers: [1] })];
  await mounted.todos.reload();
  fireEvent.click(disclosure);
  expect(screen.getByRole("textbox", { name: "New Todo title" })).toBe(field);
  expect(field.value).toBe("  exact é 🧪 日本語  ");
  expect(mounted.connected.drafts.list().map(draft => [draft.destination.surface, draft.value.title])).toContainEqual(["todos", "  exact é 🧪 日本語  "]);
  expect(mounted.app.calls.filter(call => ["todo.create", "todo.update", "todo.setBlockers", "todo.complete"].includes(call.method))).toEqual([]);
});

it("dc9841d_a_row_reads_its_choice_from_the_index", () => {
  const rows = [todo(1, { done: false }), todo(2, { blockers: [1], done: false })];
  let retained: DependencyGroupRetention | null = null;
  const project = {};
  const mount = (observe: (value: DependencyGroupRetention) => void = () => {}) => createRoot(dispose => ({ dispose, groups: createDependencyGroups({ project, key: () => "one", loaded: () => true, rows: () => treeRows(rows), playing: () => false, reduced: () => true, shown: () => true, group: () => "one", focusAfterClose: () => {}, observe }) }));
  const first = mount(value => { retained = value; });
  flush();
  first.groups.setExpanded(1, false);
  flush();
  expect(first.groups.expanded(1)).toBe(false);
  expect([...retained!.choices.keys()]).toEqual(["one\u00001"]);
  first.dispose();
  const again = mount();
  flush();
  expect(again.groups.expanded(1)).toBe(false);
  again.dispose();
});
