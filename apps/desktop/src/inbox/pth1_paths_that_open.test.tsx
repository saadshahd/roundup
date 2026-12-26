import { cleanup, fireEvent, render, screen, waitFor } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import { ToastHost } from "../testing/toastHost";
import { agent } from "../testing/nodes";
import { mountTodos } from "../todos/testHarness";
import { ConnectedProjectContext } from "../state/connectedProject";
import { RpcError } from "../app/seam";
import { TargetText } from "../terminal/TargetText";
import { InboxRow } from "./InboxRow";

afterEach(cleanup);

const node = agent("orchid", "needs-you", "see src/plan.ts", { worktree: { path: "/w/orchid", branch: "b", base: "main", adopted: false } });

const actions = { retry: () => {}, open: () => {}, busy: () => false, failure: () => null, dismiss: () => {} };

it("pth1b_inbox_uses_the_agents_folder", async () => {
  const m = await mountTodos([], true, [node]);
  render(() => <ToastHost><ConnectedProjectContext value={m.connected}><ul><InboxRow row={{ key: "orchid", arrived: false, node }} open selected={false} toggle={() => {}} actions={actions} head={() => {}} /></ul></ConnectedProjectContext></ToastHost>);
  fireEvent.click(await screen.findByRole("link", { name: "src/plan.ts" }));
  await waitFor(() => expect(m.app.openedTargets[0]).toMatchObject({ path: "/w/orchid/src/plan.ts" }));
});

const press = async (failure: RpcError) => {
  const m = await mountTodos([], true, [node]);
  m.app.openFailure = failure;
  render(() => <ToastHost><ConnectedProjectContext value={m.connected}><TargetText text="see src/plan.ts" base="/w/orchid" /></ConnectedProjectContext></ToastHost>);
  fireEvent.click(screen.getByRole("link", { name: "src/plan.ts" }));
};

it("pth1c_a_refused_open_says_why", async () => {
  await press(new RpcError(-32002, "no editor can open it"));
  await screen.findByText("no editor can open it", { exact: false }, { timeout: 1000 });
});

it("pth1a_a_missing_path_is_not_a_link", async () => {
  await press(new RpcError(-32001, "not found"));
  const path = screen.getByText("src/plan.ts", { exact: false });
  path.focus();
  await new Promise(resolve => setTimeout(resolve, 50));
  expect(screen.queryAllByRole("link")).toHaveLength(0);
  expect(document.activeElement).toBe(path);
});

it("pth1a_a_second_hover_asks_nothing", async () => {
  const m = await mountTodos([], true, [node]);
  render(() => <ToastHost><ConnectedProjectContext value={m.connected}><TargetText text="see src/plan.ts" base="/w/orchid" /></ConnectedProjectContext></ToastHost>);
  const target = screen.getByRole("link", { name: "src/plan.ts" });
  fireEvent.pointerEnter(target);
  await waitFor(() => expect(m.app.pathHomeCalls).toHaveLength(1));
  fireEvent.pointerEnter(target);
  fireEvent.focus(target);
  await new Promise(resolve => setTimeout(resolve, 50));
  expect(m.app.pathHomeCalls).toHaveLength(1);
  expect(m.app.pathHomeCalls[0]?.[0]).toBe("/w/orchid/src/plan.ts");
});
