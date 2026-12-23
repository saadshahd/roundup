import { cleanup, fireEvent, screen, waitFor, within } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import { RpcError } from "../app/seam";
import { agent } from "../testing/nodes";
import { mountTodos, todo, todoCallsTo } from "./testHarness";

afterEach(cleanup);

const mount = () => mountTodos([todo(1, { title: "Ship the login fix" })], true, [agent("a", "idle", "A", { name: "alpha" })]);

it("tm12176a_the_owner_picker_opens_straight_after_the_drawer_mounts", async () => {
  const { app } = await mount();
  const row = await screen.findByRole("button", { name: /^Idle #1 / });
  row.focus();
  fireEvent.keyDown(row, { key: "Enter", code: "Enter" });
  const panel = screen.getByRole("complementary", { name: "Drawer" });
  fireEvent.click(await within(panel).findByRole("button", { name: /Unassigned|alpha/ }));

  fireEvent.click(within(await screen.findByRole("menu", { name: "Owners for #1" })).getByText("alpha"));

  await waitFor(() => expect(todoCallsTo(app, "todo.assign")).toHaveLength(1));
});

it("tm12176b_an_action_fails_straight_after_the_row_mounts", async () => {
  const { app } = await mount();
  app.handlers["todo.assign"] = () => { throw new RpcError(-32001, "no such owner"); };

  const row = await screen.findByRole("button", { name: /^Idle #1 / });
  fireEvent.contextMenu(row);
  await app.pickMenu("Assign");
  fireEvent.click(within(await screen.findByRole("menu")).getByText("alpha"));

  await screen.findByText(/no such owner/);
  fireEvent.contextMenu(row);
  await app.pickMenu("Rename");
  await screen.findByDisplayValue("Ship the login fix");
  expect(todoCallsTo(app, "todo.assign")).toHaveLength(1);
});
