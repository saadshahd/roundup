import { cleanup, fireEvent, screen, waitFor } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import { mountTodos, todo, todoCallsTo } from "../todos/testHarness";
import { agent } from "../testing/nodes";
import { deferred } from "../pads/padsFixture";
import { RpcError } from "../app/seam";
import { questionClosed, stubDialogLayout } from "./bulkQuestionHarness";

afterEach(cleanup);

stubDialogLayout();

const WRITER = { kind: "agent", id: "writer", parent: null } as const;

const done = (count: number) => Array.from({ length: count }, (_, at) => todo(at + 1, { done: true, owner: at === 0 ? WRITER : null }));

const deleting = (app: Awaited<ReturnType<typeof mountTodos>>["app"]) => {
  const handler = app.handlers["todo.delete"];

  if (!handler) throw new Error("the fake Daemon serves todo.delete");

  return handler;
};

it("u8696a_clear_done_shows_no_owner_or_warning_text", async () => {
  const { app } = await mountTodos(done(500), true, [agent("writer", "idle", "ready")]);
  const answer = deferred<null>();
  const remove = deleting(app);
  app.handlers["todo.delete"] = async params => { await answer.promise;

 return remove(params); };

  fireEvent.click(await screen.findByRole("button", { name: "Clear done" }));
  await waitFor(() => expect(todoCallsTo(app, "todo.delete")).toHaveLength(1));
  expect(document.querySelector(".shelf-bulk")).toBeNull();
  answer.resolve(null);
  await questionClosed();
  expect(document.querySelector(".shelf-bulk")).toBeNull();
});

it("u8696a_clear_done_rows_leave_before_the_daemon_answers", async () => {
  const { app } = await mountTodos(done(3));
  const answer = deferred<null>();
  const remove = deleting(app);
  app.handlers["todo.delete"] = async params => { await answer.promise;

 return remove(params); };

  fireEvent.click(await screen.findByRole("button", { name: "Clear done" }));
  await waitFor(() => expect(document.querySelector(".shelf-done-line")).toBeNull());
  expect(todoCallsTo(app, "todo.delete")).toHaveLength(1);
  answer.resolve(null);
  await questionClosed();
});

it("u8696a_bulk_delete_of_open_todos_asks_no_question_and_warns_of_no_writer", async () => {
  const { app } = await mountTodos([todo(1, { owner: WRITER }), todo(2, { owner: WRITER })], true, [agent("writer", "idle", "ready")]);
  const answer = deferred<null>();
  const remove = deleting(app);
  app.handlers["todo.delete"] = async params => { await answer.promise;

 return remove(params); };

  fireEvent.click(await screen.findByRole("button", { name: /^(?:Idle|Blocked|Done) #1 / }), { metaKey: true });
  fireEvent.click(screen.getByRole("button", { name: /^(?:Idle|Blocked|Done) #2 / }), { metaKey: true });
  fireEvent.click(screen.getByRole("button", { name: "Delete 2" }));
  await waitFor(() => expect(todoCallsTo(app, "todo.delete")).toHaveLength(1));
  expect(document.querySelectorAll(".shelf-bulk p")).toHaveLength(0);
  answer.resolve(null);
  await questionClosed();
});

const refusedClearDone = async () => {
  const mounted = await mountTodos(done(2));
  const remove = deleting(mounted.app);
  const refusing = { now: true };

  mounted.app.handlers["todo.delete"] = params => {
    if (refusing.now) throw new RpcError(-32001, "denied");

    return remove(params);
  };

  fireEvent.click(await screen.findByRole("button", { name: "Clear done" }));
  await screen.findByText("Couldn't delete 2 Todos");

  return { ...mounted, refusing };
};

it("u8696b_a_refused_delete_restores_rows_with_one_retry", async () => {
  await refusedClearDone();
  expect(document.querySelector(".shelf-done-line")).not.toBeNull();
  // getByRole throws unless exactly one Retry shows.
  screen.getByRole("button", { name: "Retry" });
});

it("u8696b_retry_deletes_the_restored_rows", async () => {
  const { app, refusing } = await refusedClearDone();
  const answer = deferred<null>();
  const remove = deleting(app);
  refusing.now = false;
  app.handlers["todo.delete"] = async params => { await answer.promise;

 return remove(params); };

  fireEvent.click(screen.getByRole("button", { name: "Retry" }));
  // The rows leave in the click's frame, while the Daemon still holds its answer.
  await waitFor(() => expect(document.querySelector(".shelf-done-line")).toBeNull());
  expect(todoCallsTo(app, "todo.delete")).toHaveLength(2);
  answer.resolve(null);
  await questionClosed();
  expect(todoCallsTo(app, "todo.delete").map(call => call.params)).toEqual([{ operation: expect.any(String), ids: [1, 2] }, { operation: expect.any(String), ids: [1, 2] }]);
});
