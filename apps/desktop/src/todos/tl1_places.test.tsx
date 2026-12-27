import { cleanup, fireEvent, screen, waitFor } from "@solidjs/testing-library";
import type { Todo } from "@contracts/todo/Todo";
import { afterEach, expect, it } from "vitest";
import { agent, event } from "../testing/nodes";
import { USER } from "../pads/owner";
import { copy } from "./copy";
import { mountTodos, todo, todoEvent } from "./testHarness";

afterEach(cleanup);

const NAME = { a: "Ann", b: "Bo", c: "Cy", d: "Dee", e: "Eve" } as const;

const by = (id: string) => ({ kind: "agent" as const, id, parent: null });

const rail = () => [
  agent("a", "needs-you", "x", { name: NAME.a }),
  agent("b", "error", "x", { name: NAME.b }),
  agent("c", "working", "x", { name: NAME.c }),
  agent("e", "blocked", "x", { name: NAME.e }),
  agent("d", "idle", "x", { name: NAME.d }),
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

const lineOf = (id: number) => document.querySelector(`.todo-row[data-todo="${id}"] .todo-line`)?.textContent ?? "";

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
  expect(whoOf(5)).toBe(NAME.c);

  m.app.handlers["todo.listHanded"] = () => [{ todo: 6, owner: by("c"), seq: 1 }];
  m.app.emit(todoEvent("todo.updated", todo(6, { owner: by("c"), revision: 2 })));

  await waitFor(() => expect(ids()).toEqual([6, 5, 7]));
  expect(whoOf(6)).toBe(NAME.c);
});

it("tl1_second_line_words_by_place", async () => {
  await mountTodos(fixture(), true, rail());
  await unfoldDone();
  await waitFor(() => expect(ids()).toHaveLength(9));

  expect(lineOf(1)).toContain(copy.yours);
  expect(lineOf(1)).not.toContain(copy.yoursFrom(""));
  expect(lineOf(2)).toContain(copy.yoursFrom(NAME.a));
  expect(lineOf(3)).toContain(copy.agentNeedsYou(NAME.a));
  expect(lineOf(4)).toContain(copy.agentFailed(NAME.b));
  expect(whoOf(5)).toBe(NAME.c);
  expect(lineOf(6)).toContain(copy.agentWaits(NAME.e));
  expect(lineOf(7)).toContain(copy.noAgentYet);
  expect(lineOf(7)).toContain(copy.afterTodo("todo 3"));
  expect(whoOf(8)).toBe(NAME.d);
  expect(whoOf(9)).toBe(NAME.d);
});

it("tl1_a_single_agent_scope_drops_its_bare_name", async () => {
  const m = await mountTodos(fixture(), true, rail());
  await waitFor(() => expect(whoOf(5)).toBe(NAME.c));

  m.connected.rail.select("c");
  await waitFor(() => expect(ids()).toContain(5));
  await waitFor(() => expect(document.querySelector('.todo-row[data-todo="5"] .todo-line-who')).toBeNull());
  expect(lineOf(5)).not.toContain(NAME.c);

  m.connected.rail.select("a");
  await waitFor(() => expect(lineOf(3)).toContain(copy.agentNeedsYou(NAME.a)));
  expect(lineOf(2)).toContain(copy.yoursFrom(NAME.a));
});

it("tl1_the_order_follows_each_accepted_change", async () => {
  const m = await mountTodos(fixture().slice(0, 8), true, rail());
  await waitFor(() => expect(ids().slice(0, 6)).toEqual([1, 2, 3, 4, 5, 6]));
  const before = ids();

  m.store.todos = m.store.todos.map(item => item.id === 4 ? { ...item, owner: USER, revision: 2 } : item);
  expect(ids()).toEqual(before);

  m.app.emit(event({ name: "todo.updated", data: todo(4, { owner: USER, revision: 2 }) }));

  await waitFor(() => expect(ids().slice(0, 6)).toEqual([1, 2, 4, 3, 5, 6]));
  expect(lineOf(4)).toContain(copy.yours);
  expect(lineOf(4)).not.toContain(copy.agentFailed(NAME.b));
});

it("tl6_a_focused_row_keeps_focus_when_its_agents_status_moves_it", async () => {
  const m = await mountTodos([todo(1, { owner: USER }), todo(7), todo(8, { owner: by("d") })], true, rail());
  fireEvent.click(await screen.findByRole("button", { name: /^2 to come/ }));
  await waitFor(() => expect(ids()).toEqual([1, 7, 8]));
  const button = () => document.querySelector<HTMLElement>('.todo-row[data-todo="8"] .todo-row-button');
  const status = (status_revision: string, kind: "working" | "idle") => m.app.emit(event({ name: "agent.status", data: { id: "d", status: { kind, label: "x", since: 0, finished: "0" }, status_revision, attempt: "1" } }));

  button()?.focus();
  expect(document.activeElement).toBe(button());
  status("2", "working");
  await waitFor(() => expect(ids()).toEqual([1, 8, 7]));
  await waitFor(() => expect(document.activeElement).toBe(button()));

  status("3", "idle");
  await waitFor(() => expect(ids()).toEqual([1, 7, 8]));
  await waitFor(() => expect(document.activeElement).toBe(button()));
});
