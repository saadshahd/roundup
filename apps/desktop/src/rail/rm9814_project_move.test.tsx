import { cleanup, screen, waitFor } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import { RpcError } from "../app/seam";
import { agent, workstream } from "../testing/nodes";
import { chooseAction, mountRail, rowOf } from "./railFixture";
import { copy } from "./copy";

afterEach(cleanup);

const bundle = { from_dir: "/p", nodes: [], todos: [], pads: [], stays: [] };

const moved = { ids: [], todos: [], pads: [], notes: [], stays: [] };

const rows = () => [workstream("team", { id: "w" }), agent("kid", "done", "finished", { parent: "w", terminal_id: null })];

const mountWithTarget = async () => {
  const forProject = (path: string) => mounted.app.of(path);
  const routing = { open: () => [{ name: "p", path: "/p" }, { name: "b", path: "/b" }], app: { forProject } };
  const mounted = await mountRail(rows(), [], () => null, () => false, { routing });

  mounted.app.handlers["rail.moveToProject"] = () => bundle;

  return mounted;
};

it("rm9814a_the_rail_shows_the_move_in_the_target_project", async () => {
  const gone = new Set<string>();
  const mounted = await mountWithTarget();
  const tree = mounted.app.handlers["rail.tree"];

  mounted.app.handlers["rail.tree"] = async params => ((await tree?.(params)) ?? []).filter(node => !gone.has(node.id));
  mounted.app.handlers["rail.remove"] = ({ id }) => {
    gone.add(id);
    gone.add("kid");

    return { removed: [], kept: [], deletion: null };
  };

  mounted.app.of("/b").handlers["rail.moveFromProject"] = () => moved;
  await mounted.rail.settled();

  await chooseAction(mounted.app, "team", "b");

  await waitFor(() => expect(screen.queryAllByRole("treeitem")).toHaveLength(0));
  expect(mounted.app.of("/b").calls.map(call => call.method)).toContain("rail.moveFromProject");
  expect(mounted.app.calls.filter(call => call.method === "rail.moveToProject").map(call => call.params)).toEqual([{ id: "w" }]);
  expect(mounted.app.calls.filter(call => call.method === "rail.remove").map(call => call.params)).toEqual([{ id: "w", operation: "moved" }]);
});

it("rm9814e_the_rail_shows_the_reason_and_keeps_the_rows", async () => {
  const mounted = await mountWithTarget();

  mounted.app.of("/b").handlers["rail.moveFromProject"] = () => {
    throw new RpcError(-32602, "b has no room for it");
  };

  await mounted.rail.settled();

  await chooseAction(mounted.app, "team", "b");

  await screen.findByText(new RegExp(`${copy.moveFailed("team")}.*b has no room for it`));
  expect(rowOf("team")).toBeTruthy();
  expect(mounted.app.calls.some(call => call.method === "rail.remove")).toBe(false);
});
