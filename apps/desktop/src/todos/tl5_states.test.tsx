import { cleanup, fireEvent, render, screen, waitFor } from "@solidjs/testing-library";
import type { TodoRow } from "@contracts/todo/TodoRow";
import { afterEach, expect, it } from "vitest";
import { createNow, DisplayClockContext } from "../state/clock";
import { connectProject, ConnectedProjectContext } from "../state/connectedProject";
import { createFakeApp } from "../testing/fakeApp";
import { showEverything, withScopeRow } from "../testing/showEverything";
import { todoHandlers } from "../testing/stores";
import { ToastHost } from "../testing/toastHost";
import { Layout } from "../window/Layout";
import { copy } from "./copy";
import { Todos } from "./Todos";
import { todo, todoCallsTo } from "./testHarness";

afterEach(cleanup);

const mountWith = async (list: () => Promise<TodoRow[]> | TodoRow[]) => {
  const app = createFakeApp();
  app.handlers["rail.tree"] = () => withScopeRow([]);
  Object.assign(app.handlers, todoHandlers({ todos: [] }, () => {}));
  app.handlers["todo.list"] = list;

  const connected = await connectProject(app, { name: "p", path: `/test-todos/${crypto.randomUUID()}` }, () => true, () => 0);
  await connected.rail.settled();
  await showEverything(connected);

  render(() => {
    const now = createNow(() => 0, () => false);

    return <DisplayClockContext value={now.subscribe}><ToastHost><ConnectedProjectContext value={connected}>
      <Layout header="roundup" rail={null} centre={null} shelf={<Todos />} overlay={null} />
    </ConnectedProjectContext></ToastHost></DisplayClockContext>;
  });

  return app;
};


const loading = () => screen.queryByText(copy.loadingTodos);

const failed = () => screen.queryByText(copy.todosUnread);

const empty = () => screen.queryByText(copy.noTodosYet);

it("tl5_pending_failed_and_empty_are_three_states", async () => {
  await mountWith(() => new Promise(() => {}));
  await waitFor(() => expect(loading()).not.toBeNull());
  expect(failed()).toBeNull();
  expect(empty()).toBeNull();
  cleanup();

  await mountWith(() => Promise.reject(new Error("no daemon")));
  await waitFor(() => expect(failed()).not.toBeNull());
  expect(screen.getByRole("button", { name: copy.retry })).toBeDefined();
  expect(loading()).toBeNull();
  expect(empty()).toBeNull();
  cleanup();

  await mountWith(() => []);
  await waitFor(() => expect(empty()).not.toBeNull());
  expect(loading()).toBeNull();
  expect(failed()).toBeNull();
  expect(screen.queryByRole("button", { name: copy.retry })).toBeNull();
});

it("tl5_retry_reads_again", async () => {
  let fail = true;
  const app = await mountWith(() => fail ? Promise.reject(new Error("no daemon")) : [todo(1)]);
  await waitFor(() => expect(failed()).not.toBeNull());
  const reads = todoCallsTo(app, "todo.list").length;

  fireEvent.click(screen.getByRole("button", { name: copy.retry }));
  await waitFor(() => expect(todoCallsTo(app, "todo.list").length).toBeGreaterThan(reads));
  await waitFor(() => expect(failed()).not.toBeNull());
  const again = todoCallsTo(app, "todo.list").length;
  expect(again).toBeGreaterThan(reads);
  expect(empty()).toBeNull();

  fail = false;
  fireEvent.click(screen.getByRole("button", { name: copy.retry }));
  await waitFor(() => expect(failed()).toBeNull());
  expect(todoCallsTo(app, "todo.list").length - again).toBe(1);
  expect(await screen.findByRole("button", { name: /^Idle #1 / })).toBeDefined();
  expect(empty()).toBeNull();
});
