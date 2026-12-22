import { expect } from "vitest";
import { render } from "@solidjs/testing-library";
import type { EventData } from "@contracts/EventData";
import type { Pad } from "@contracts/pad/Pad";
import type { Todo } from "@contracts/todo/Todo";
import { USER } from "./nodes";
import { createFakeApp } from "./fakeApp";
import { padHandlers, todoHandlers } from "./stores";
import type { PadStore, TodoStore } from "./stores";
import { connectProject, ConnectedProjectContext } from "../state/connectedProject";
import { usePadList } from "../pads/padList";
import { useTodoList } from "../todos/todoList";

export const padRow = (name: string, over: Partial<Pad> = {}): Pad => ({ incarnation: `i-${name}`, name, text: "", updated_at: 0, revision: 1, home: null, visibility: "shown", creator: USER, ...over });

export const todoRow = (id: number, over: Partial<Todo> = {}): Todo => ({ id, title: `todo ${id}`, body: "", done: false, revision: 1, blockers: [], blocked: false, created_at: 0, updated_at: 0, creator: USER, home: null, owner: null, refs: [], priority: null, pr: null, ...over });

export const openLists = async (pads: Pad[], todos: Todo[]) => {
  const app = createFakeApp();
  const padStore: PadStore = { pads, history: [] };
  const todoStore: TodoStore = { todos };

  Object.assign(app.handlers, padHandlers(padStore, () => {}), todoHandlers(todoStore, () => {}));
  const connected = await connectProject(app, { name: "p", path: `/rig/${crypto.randomUUID()}` }, () => true, () => 0);

  type Lists = { pads: ReturnType<typeof usePadList>; todos: ReturnType<typeof useTodoList> };

  let found: Lists | undefined;

  const Probe = () => {
    found = { pads: usePadList(), todos: useTodoList() };

    return <i />;
  };

  render(() => <ConnectedProjectContext value={connected}><Probe /></ConnectedProjectContext>);

  if (!found) throw new Error("the lists did not mount");

  const open = found;

  await open.pads.settled();
  await expect.poll(open.todos.isLoaded).toBe(true);

  const count = (method: string) => app.calls.filter(call => call.method === method).length;
  const push = (data: EventData) => app.emit({ actor: USER, ...data });

  return { app, padStore, todoStore, pads: open.pads, todos: open.todos, count, push };
};
