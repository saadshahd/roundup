import { cleanup, fireEvent, screen, waitFor } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import { questionClosed, stubDialogLayout } from "../shelf/bulkQuestionHarness";
import { mountTodos, todo, todoCallsTo } from "./testHarness";

afterEach(cleanup);

stubDialogLayout();

const fold = (name: RegExp) => screen.getByRole("button", { name });

it("tl2_fold_lines_count_their_places", async () => {
  await mountTodos([todo(1), todo(2), todo(3, { done: true })]);

  await waitFor(() => expect(fold(/^2 to come/).getAttribute("aria-expanded")).toBe("true"));
  expect(fold(/^1 done/).getAttribute("aria-expanded")).toBe("false");
});

it("tl2_a_fold_line_toggles_from_anywhere_on_it", async () => {
  await mountTodos([todo(1), todo(3, { done: true })]);
  const done = await screen.findByRole("button", { name: /^1 done/ });

  fireEvent.click(done);
  await waitFor(() => expect(done.getAttribute("aria-expanded")).toBe("true"));
  fireEvent.click(done);
  await waitFor(() => expect(done.getAttribute("aria-expanded")).toBe("false"));
});

it("tl2_to_come_starts_open_only_when_nothing_leads", async () => {
  await mountTodos([todo(1, { handling: "user" }), todo(2)]);
  const folded = await screen.findByRole("button", { name: /^1 to come/ });
  expect(folded.getAttribute("aria-expanded")).toBe("false");
  cleanup();

  await mountTodos([todo(1), todo(2)]);
  const open = await screen.findByRole("button", { name: /^2 to come/ });
  expect(open.getAttribute("aria-expanded")).toBe("true");
  cleanup();

  await mountTodos([todo(1, { done: true })]);
  expect(screen.queryByRole("button", { name: /to come/ })).toBeNull();
  expect((await screen.findByRole("button", { name: /^1 done/ })).getAttribute("aria-expanded")).toBe("false");
});

it("tl2_clear_done_confirms_then_clears", async () => {
  const { app } = await mountTodos([todo(1, { done: true }), todo(2, { done: true }), todo(3)]);

  fireEvent.click(await screen.findByRole("button", { name: "Clear done" }));
  await questionClosed();
  expect(todoCallsTo(app, "todo.delete").map(call => call.params)).toEqual([{ operation: expect.any(String), ids: [1, 2] }]);
});
