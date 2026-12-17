import { cleanup, screen, waitFor } from "@solidjs/testing-library";
import { createRoot } from "solid-js";
import { afterEach, expect, it, vi } from "vitest";
import { provideFocusTarget } from "../keys/focus";
import { RpcError } from "../app/seam";
import { agent, workstream } from "../testing/nodes";
import { chooseAction, mountRail, rowOf } from "./railFixture";
import { copy } from "./copy";
import { moveTargets, projectTabDrop } from "./moveTargets";

afterEach(cleanup);

const bundle = { from_dir: "/p", nodes: [], todos: [], pads: [], stays: [] };

const moved = { ids: [], todos: [], pads: [], notes: [], stays: [] };

const rows = () => [workstream("team", { id: "w" }), agent("kid", "done", "finished", { parent: "w", terminal_id: null })];

const mountWithTarget = async () => {
  const forProject = (path: string) => mounted.app.of(path);
  const routing = { open: () => [{ name: "p", path: "/p" }, { name: "b", path: "/b" }], app: { forProject } };
  const mounted = await mountRail(rows(), [], () => null, () => false, { routing });

  mounted.app.handlers["rail.moveToProject"] = () => bundle;

  return { ...mounted, routing };
};

const projectTab = (path: string, left: number) => createRoot(() => {
  const tab = document.body.appendChild(document.createElement("div"));

  vi.spyOn(tab, "getBoundingClientRect").mockReturnValue(new DOMRect(left, 0, 100, 30));
  provideFocusTarget(`project.tab.${path}`, tab);
});

it("rm9814a_a_row_dropped_on_another_projects_tab_moves_there", async () => {
  const mounted = await mountWithTarget();

  mounted.app.of("/b").handlers["rail.moveFromProject"] = () => moved;
  mounted.app.handlers["rail.remove"] = () => ({ removed: [], kept: [], deletion: null });
  await mounted.rail.settled();
  projectTab("/p", 0);
  projectTab("/b", 100);

  const drop = projectTabDrop(moveTargets(mounted.routing, { app: mounted.app, path: "/p", name: "p", rail: mounted.rail }), id => mounted.rail.nodes.find(node => node.id === id));

  expect(drop.target("w", 50, 10)).toBeNull();
  const target = drop.target("w", 150, 10);

  expect(target?.project.path).toBe("/b");

  if (target) drop.onDropOutside("w", target);

  await waitFor(() => expect(mounted.app.of("/b").calls.map(call => call.method)).toContain("rail.moveFromProject"));
  expect(mounted.app.calls.filter(call => call.method === "rail.moveToProject").map(call => call.params)).toEqual([{ id: "w" }]);
});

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
  expect(mounted.app.calls.filter(call => call.method === "rail.remove").map(call => call.params)).toEqual([{ id: "w", operation: expect.stringMatching(/^moved-/) }]);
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

const failedRemove = async (rollbackFails: boolean) => {
  const mounted = await mountWithTarget();
  const target = mounted.app.of("/b");
  let removes = 0;

  mounted.app.handlers["rail.moveToProject"] = () => ({ ...bundle, nodes: [{ node: workstream("team", { id: "w" }) }] });

  target.handlers["rail.moveFromProject"] = () => ({ ...moved, ids: [{ from: "w", to: "w2" }] });
  target.handlers["rail.remove"] = () => {
    removes += 1;

    if (removes === 1) throw new RpcError(-32602, "the folder is busy");

    if (rollbackFails) throw new RpcError(-32602, "b is closed");

    return { removed: [], kept: [], deletion: null };
  };

  await mounted.rail.settled();
  await chooseAction(mounted.app, "team", "b");

  return target;
};

it("rm9814h_a_failed_source_remove_rolls_back_the_target", async () => {
  const target = await failedRemove(false);

  await waitFor(() => expect(screen.getByText(new RegExp(copy.moveFailed("team")))).toBeTruthy());
  expect(target.calls.filter(call => call.method === "rail.remove").map(call => call.params)).toEqual([{ id: "w", operation: expect.stringMatching(/^moved-/) }, { id: "w2", scope: "all" }]);
});

it("rm9814h_a_failed_rollback_says_the_item_is_in_both_projects", async () => {
  await failedRemove(true);

  await waitFor(() => expect(screen.getByText(/both Projects, p and b/)).toBeTruthy());
});

it("rm9814k_a_running_agent_that_stays_refuses_the_move", async () => {
  const mounted = await mountWithTarget();
  const target = mounted.app.of("/b");

  mounted.app.handlers["rail.moveToProject"] = () => ({ ...bundle, nodes: [{ node: workstream("team", { id: "w" }) }] });
  let removes = 0;

  target.handlers["rail.moveFromProject"] = () => ({ ...moved, ids: [{ from: "w", to: "w2" }] });
  target.handlers["rail.remove"] = () => {
    removes += 1;

    return { removed: [], kept: removes === 1 ? [{ id: "a1", kind: "agent", name: "first", reason: "running" }] : [], deletion: null };
  };

  await mounted.rail.settled();
  await chooseAction(mounted.app, "team", "b");

  await screen.findByText(/Not moved: team.*stop first first/);
  expect(target.calls.filter(call => call.method === "rail.remove").map(call => call.params)).toEqual([{ id: "w", operation: expect.stringMatching(/^moved-/) }, { id: "w2", scope: "all" }]);
});

it("rm9814l_each_move_removes_its_source_under_its_own_key", async () => {
  const mounted = await mountWithTarget();

  mounted.app.handlers["rail.remove"] = () => ({ removed: [], kept: [], deletion: null });
  mounted.app.of("/b").handlers["rail.moveFromProject"] = () => moved;
  await mounted.rail.settled();

  await chooseAction(mounted.app, "team", "b");
  await chooseAction(mounted.app, "team", "b");

  await waitFor(() => expect(mounted.app.calls.filter(call => call.method === "rail.remove")).toHaveLength(2));
  const keys = mounted.app.calls.filter(call => call.method === "rail.remove").map(call => JSON.stringify(call.params));
  expect(new Set(keys).size).toBe(2);
});

it("rm9814j_the_app_reads_a_storage_refusal_as_not_moved", async () => {
  const mounted = await mountWithTarget();

  mounted.app.of("/b").handlers["rail.moveFromProject"] = () => {
    throw new RpcError(-32003, "kid's conversation is saved twice");
  };

  await mounted.rail.settled();
  await chooseAction(mounted.app, "team", "b");

  await screen.findByText(new RegExp(`${copy.moveFailed("team")}.*kid's conversation is saved twice`));
  expect(screen.queryByText(/Delivery is unconfirmed/)).toBeNull();
  expect(rowOf("team")).toBeTruthy();
});
