import { cleanup, fireEvent, screen, waitFor, within } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import { RpcError } from "../app/seam";
import { notice, notices } from "../testing/notices";
import { mountTodos, todo, todoCallsTo } from "./testHarness";

afterEach(cleanup);

const panel = () => screen.getByRole("complementary", { name: "Drawer" });

const toasts = () => screen.getByRole("region", { name: "Updates" });

const messageLines = () => [...panel().querySelectorAll(".message-body")];

it("u7310d_todo_failures_show_as_toasts", async () => {
  const m = await mountTodos([todo(1)]);
  const row = await screen.findByRole("button", { name: /^Idle #1 / });
  row.focus();
  fireEvent.keyDown(row, { key: "Enter", code: "Enter" });
  await within(panel()).findByRole("region", { name: "Activity" });
  expect(messageLines()).toEqual([]);
  const field = within(panel()).getByRole<HTMLTextAreaElement>("textbox", { name: "Write a comment" });
  m.app.handlers["todo.comment"] = () => Promise.reject(new RpcError(-32003, "Daemon said no"));
  fireEvent.input(field, { target: { value: "keep me" } });
  fireEvent.click(within(panel()).getByRole("button", { name: "Comment" }));
  await waitFor(() => expect(todoCallsTo(m.app, "todo.comment")).toHaveLength(1));

  const shown = await waitFor(() => notice("alert"));
  expect(notices("alert")).toEqual([shown]);
  expect(toasts().contains(shown)).toBe(true);
  expect(messageLines()).toEqual([]);
  expect(field.value).toBe("keep me");

  fireEvent.click(within(toasts()).getByRole("button", { name: "Dismiss" }));
  await waitFor(() => expect(shown.isConnected).toBe(false));
  expect(notices("alert")).toEqual([]);
  expect(messageLines()).toEqual([]);
});

it.each(["priority", "delete"] as const)("u4698d_a_refused_%s_shows_a_toast_and_keeps_the_drawer", async action => {
  const m = await mountTodos([todo(1)]);
  const row = await screen.findByRole("button", { name: /^Idle #1 / });
  row.focus();
  fireEvent.keyDown(row, { key: "Enter", code: "Enter" });
  await within(panel()).findByRole("region", { name: "Activity" });
  m.app.handlers[action === "delete" ? "todo.delete" : "todo.update"] = () => { throw new RpcError(-32003, "Daemon said no"); };

  fireEvent.click(within(panel()).getByRole("button", { name: action === "delete" ? "More actions" : "Priority" }));
  fireEvent.click(await screen.findByRole("menuitem", { name: action === "delete" ? "Delete Todo" : "Urgent" }));

  const shown = await waitFor(() => notice("alert"));
  expect(toasts().contains(shown)).toBe(true);
  expect(panel().hasAttribute("inert")).toBe(false);
  expect(panel().isConnected).toBe(true);
});
