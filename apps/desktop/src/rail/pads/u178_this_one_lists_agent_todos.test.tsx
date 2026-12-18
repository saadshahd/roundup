import { DisplayClockContext } from "../../state/clock";
import { ToastHost } from "../../testing/toastHost";
import { cleanup, fireEvent, render, waitFor, within } from "@solidjs/testing-library";
import { openFoldedRail, showEverything, withScopeRow } from "../../testing/showEverything";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { Actor } from "@contracts/Actor";
import type { RailNode } from "@contracts/agent/RailNode";
import type { Pad } from "@contracts/pad/Pad";
import type { Todo } from "@contracts/todo/Todo";
import type { TodoRow } from "@contracts/todo/TodoRow";
import { DrawerHost } from "../../drawer/DrawerHost";
import { Pads } from "../../pads/Pads";
import { ConnectedProjectContext, connectProject } from "../../state/connectedProject";
import { createFakeApp } from "../../testing/fakeApp";
import { agent, event, NOW, workstream } from "../../testing/nodes";
import { padHandlers, todoHandlers } from "../../testing/stores";
import type { PadStore, TodoStore } from "../../testing/stores";
import { Todos } from "../../todos/Todos";
import { todo } from "../../todos/testHarness";
import * as topology from "../../state/railTopology";
import { copy } from "../copy";
import * as todoList from "../../todos/todoList";
import { rowOf, settled } from "../railFixture";
import { Rail } from "../Rail";

afterEach(() => { cleanup(); localStorage.clear(); vi.restoreAllMocks(); });

const by = (id: string): Actor => ({ kind: "agent", id, parent: null });

const padOf = (name: string): Pad => ({ incarnation: `fixture-${name}`, name, text: "", updated_at: 0, revision: 1, home: null, creator: { kind: "user" as const, id: "you", parent: null }, visibility: "shown" as const });

const mount = async (tree: RailNode[], todos: Todo[], pads: Pad[] = [], railOnly = false) => {
  const padState: PadStore = { pads, history: [] };
  const store: TodoStore = { todos };
  const app = createFakeApp();
  app.handlers["rail.tree"] = () => withScopeRow(tree);
  Object.assign(app.handlers, padHandlers(padState, (data) => app.emit(event(data))));
  Object.assign(app.handlers, todoHandlers(store, (data) => app.emit(event(data))));

  const connected = await connectProject(app, { name: "p", path: "/p" }, () => true, () => NOW);
  await showEverything(connected);

  render(() => (
    <DisplayClockContext value={() => () => 0}><ToastHost><ConnectedProjectContext value={connected}>
      <Rail />
      {railOnly ? null : <><Pads /><Todos /></>}
      <DrawerHost drawer={connected.drawer} reducedMotion={() => true} />
    </ConnectedProjectContext></ToastHost></DisplayClockContext>
  ));

  await connected.rail.settled();
  await openFoldedRail();

  return { app, store, connected };
};

const TREE = [
  workstream("w1", { name: "ship" }),
  workstream("w2", { name: "other", order: 1 }),
  agent("a1", "working", "x", { name: "auth", parent: "w1" }),
  agent("a2", "working", "x", { name: "docs", parent: "w1", order: 1 }),
  agent("a3", "working", "x", { name: "misc", parent: "w2" }),
];

describe("u178 this one lists every open Todo of the Workstream", () => {


  it("u178_the_control_is_named_by_what_it_holds", async () => {
    await mount(TREE, [todo(2, { home: "w1", creator: by("a1") }), todo(3, { home: "w1", creator: by("a2") })], [padOf("n")]);

    // U7488c: the count is not visible, so its name reads it.
    for (const row of ["a1", "a2"]) {
      const button = await waitFor(() => within(document.querySelector(`.rail-row[data-id="${row}"]`)!).getByRole("button", { name: "0/1 Todos" }));

      fireEvent.keyDown(document, { key: "Tab" });
      button.focus();
      button.blur();
    }
  });


});

// Instrument reads of the real shared list only in the Rail-only mount. No Shelf/Drawer scan
// is charged to this pass, and the production counter (not a test double) consumes every item.
const observeVisits = () => {
  let visits = 0;
  const original = todoList.useTodoList;
  vi.spyOn(todoList, "useTodoList").mockImplementation(() => {
    const list = original();

    return { ...list, all: () => {
      const observed = [...list.all()];
      observed[Symbol.iterator] = function* (): Generator<TodoRow, undefined, unknown> {
        for (const todo of list.all()) { visits += 1; yield todo; }

        return undefined;
      };

      return observed;
    } };
  });

  return { read: () => visits, reset: () => { visits = 0; } };
};

const countedTodos = () => [
  todo(1, { creator: by("a0"), owner: by("a1") }),
  todo(2, { creator: by("a0"), done: true }),
  todo(3, { creator: { kind: "user", id: "you", parent: null }, owner: by("a0") }),
  todo(4, { creator: by("unmounted") }),
];

it.each([1, 10, 40])("u5645b_one_todo_pass_counts_creators_for_every_agent (%i Agents)", async count => {
  const visits = observeVisits();
  const nodes = Array.from({ length: count }, (_, at) => agent(`a${at}`, "working", "x", { order: at }));
  const { connected } = await mount(nodes, countedTodos(), [], true);
  const control = await waitFor(() => within(rowOf("a0")).getByRole("button", { name: "1/2 Todos" }));
  expect(visits.read()).toBe(4);

  for (let at = 1; at < count; at += 1) expect(rowOf(`a${at}`).querySelector("[data-pads-control]")).toBeNull();
  fireEvent.click(control);
  await settled();
  expect(connected.padsOwner()).toBe("a0");
  expect(connected.padsTab()).toBe("todos");
  expect(visits.read()).toBe(4);
});

it("u5645b_todo_revisions_update_counts_without_row_rescans", async () => {
  const construction = vi.spyOn(topology, "railTopology");
  const visits = observeVisits();
  const nodes = [agent("a0", "working", "x"), agent("a1", "working", "x", { order: 1 })];
  const { connected, app, store } = await mount(nodes, countedTodos(), [], true);
  await waitFor(() => within(rowOf("a0")).getByRole("button", { name: copy.todoProgress(1, 2) }));
  expect(visits.read()).toBe(4);
  const built = construction.mock.calls.length;
  fireEvent.click(rowOf("a0"));
  rowOf("a0").focus();
  await settled();
  const row = rowOf("a0");
  const node = connected.rail.nodes.find(node => node.id === "a0");
  visits.reset();

  const refresh = async (todos: Todo[], expected: [number, number][]) => {
    const before = store.todos;
    store.todos = todos;

    for (const gone of before.filter(old => !todos.some(todo => todo.id === old.id))) app.emit(event({ name: "todo.deleted", data: { id: gone.id } }));

    for (const todo of todos) {
      const old = before.find(old => old.id === todo.id);

      if (old?.done !== todo.done || old?.creator.id !== todo.creator.id || old?.owner?.id !== todo.owner?.id) app.emit(event({ name: "todo.updated", data: todo }));
    }

    for (const [at, [done, count]] of expected.entries()) {
      await waitFor(() => expect(rowOf(`a${at}`).querySelector("[data-pads-control]")?.getAttribute("aria-label") ?? null).toBe(count ? copy.todoProgress(done, count) : null));
    }

    await settled();
    expect(visits.read()).toBeGreaterThan(0);

    expect(construction.mock.calls.length).toBe(built);
    expect(rowOf("a0")).toBe(row);
    expect(connected.rail.nodes.find(node => node.id === "a0")).toBe(node);
    expect(document.activeElement).toBe(row);
    expect(connected.rail.selected()).toBe("a0");
    visits.reset();
  };

  await refresh([...countedTodos(), todo(5, { creator: by("a1") })], [[1, 2], [0, 1]]);
  await refresh([...countedTodos().map(todo => ({ ...todo, done: true })), todo(5, { creator: by("a1") })], [[2, 2], [0, 1]]);
  await refresh([countedTodos()[0]!, countedTodos()[2]!, countedTodos()[3]!], [[0, 1], [0, 0]]);
  await refresh([todo(1, { creator: by("a1") }), countedTodos()[2]!, countedTodos()[3]!], [[0, 0], [0, 1]]);
  app.handlers["rail.tree"] = () => [...nodes, agent("extra", "working", "x")];
  await connected.rail.refresh();
  connected.rail.select("a1");
  await settled();
  expect(rowOf("extra")).toBeTruthy();
  expect(visits.read()).toBe(0);
  expect(construction.mock.calls.length).toBe(built + 1);
});
