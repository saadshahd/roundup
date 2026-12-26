import { cleanup, fireEvent, screen, waitFor } from "@solidjs/testing-library";
import type { Todo } from "@contracts/todo/Todo";
import { afterEach, expect, it } from "vitest";
import { agent, event } from "../testing/nodes";
import { USER } from "../pads/owner";
import { mountTodos, todo, todoEvent } from "./testHarness";

afterEach(cleanup);

const by = (id: string) => ({ kind: "agent" as const, id, parent: null });

const rail = () => [
  agent("a", "needs-you", "x", { name: "Ann" }),
  agent("b", "error", "x", { name: "Bo" }),
  agent("c", "working", "x", { name: "Cy" }),
  agent("e", "blocked", "x", { name: "Eve" }),
  agent("d", "idle", "x", { name: "Dee" }),
];

const fixture = (): Todo[] => [
  todo(1, { owner: USER }),
  todo(2, { handling: "user", creator: by("a") }),
  todo(3, { owner: by("a") }),
  todo(4, { owner: by("b") }),
  todo(5, { owner: by("c") }),
  todo(6, { owner: by("e") }),
  todo(7, { blockers: [3], blocked: true }),
  todo(8, { owner: by("d") }),
  todo(9, { owner: by("d"), done: true }),
];

const ids = () => [...document.querySelectorAll<HTMLElement>(".todo-row[data-todo]")].map(row => Number(row.dataset.todo));

const lineOf = (id: number) => document.querySelector(`.todo-row[data-todo="${id}"] .todo-line`)!.textContent ?? "";

const whoOf = (id: number) => document.querySelector(`.todo-row[data-todo="${id}"] .todo-line-who`)?.textContent ?? null;

const unfoldDone = async () => {
  const done = await screen.findByRole("button", { name: /^1 done/ });
  fireEvent.click(done);
  await waitFor(() => expect(done.getAttribute("aria-expanded")).toBe("true"));
};

it("tl1_places_order_the_open_todos", async () => {
  await mountTodos(fixture().toReversed(), true, rail());
  await unfoldDone();

  await waitFor(() => expect(ids()).toEqual([1, 2, 3, 4, 5, 6, 7, 8, 9]));
  expect(screen.getByRole("button", { name: /^2 to come/ })).toBeDefined();
  expect(document.querySelectorAll(".todo-row[data-todo]")).toHaveLength(9);
});

it("tl1_an_agents_current_todo_is_the_unblocked_one_handed_last", async () => {
  const m = await mountTodos([todo(5, { owner: by("c") }), todo(6, { owner: by("c") }), todo(7, { owner: by("c"), blockers: [5], blocked: true })], true, rail());

  await waitFor(() => expect(ids()).toEqual([5, 6, 7]));
  expect(whoOf(5)).toBe("Cy");

  m.app.handlers["todo.listHanded"] = () => [{ todo: 6, owner: by("c"), seq: 1 }];
  m.app.emit(todoEvent("todo.updated", todo(6, { owner: by("c"), revision: 2 })));

  await waitFor(() => expect(ids()).toEqual([6, 5, 7]));
  expect(whoOf(6)).toBe("Cy");
});

it("tl1_second_line_words_by_place", async () => {
  await mountTodos(fixture(), true, rail());
  await unfoldDone();
  await waitFor(() => expect(ids()).toHaveLength(9));

  expect(lineOf(1)).toContain("Yours");
  expect(lineOf(1)).not.toContain("from");
  expect(lineOf(2)).toContain("Yours, from Ann");
  expect(lineOf(3)).toContain("Ann waits on you");
  expect(lineOf(4)).toContain("Bo stopped with an error");
  expect(whoOf(5)).toBe("Cy");
  expect(lineOf(6)).toContain("Eve is waiting");
  expect(lineOf(7)).toContain("No Agent yet");
  expect(lineOf(7)).toContain("after “todo 3”");
  expect(whoOf(8)).toBe("Dee");
  expect(whoOf(9)).toBe("Dee");
});

it("tl1_a_single_agent_scope_drops_its_bare_name", async () => {
  const m = await mountTodos(fixture(), true, rail());
  await waitFor(() => expect(whoOf(5)).toBe("Cy"));

  m.connected.rail.select("c");
  await waitFor(() => expect(ids()).toContain(5));
  await waitFor(() => expect(document.querySelector('.todo-row[data-todo="5"] .todo-line-who')).toBeNull());
  expect(lineOf(5)).not.toContain("Cy");

  m.connected.rail.select("a");
  await waitFor(() => expect(lineOf(3)).toContain("Ann waits on you"));
  expect(lineOf(2)).toContain("Yours, from Ann");
});

it("tl1_the_order_follows_each_accepted_change", async () => {
  const m = await mountTodos(fixture().slice(0, 8), true, rail());
  await waitFor(() => expect(ids().slice(0, 6)).toEqual([1, 2, 3, 4, 5, 6]));
  const before = ids();

  m.store.todos = m.store.todos.map(item => item.id === 4 ? { ...item, owner: USER, revision: 2 } : item);
  expect(ids()).toEqual(before);

  m.app.emit(event({ name: "todo.updated", data: m.store.todos.find(item => item.id === 4)! }));

  await waitFor(() => expect(ids().slice(0, 6)).toEqual([1, 2, 4, 3, 5, 6]));
  expect(lineOf(4)).toContain("Yours");
  expect(lineOf(4)).not.toContain("stopped with an error");
});
