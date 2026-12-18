import { cleanup, fireEvent, waitFor } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import type { RailNode } from "@contracts/agent/RailNode";
import { agent, door } from "../../testing/nodes";
import { exitedTerminal, mountRail, railCallsTo, rowOf } from "../railFixture";

afterEach(cleanup);

const worktree = { path: "/w/x", branch: "roundup/x", base: "main", adopted: false };

const machines = ["box", "dead", "lab"].map(name => ({ name, details: {}, reachable: name !== "dead" }));

const offered = async (node: RailNode) => {
  const { app } = await mountRail([node], [exitedTerminal("x", 0)], undefined, undefined, { machines });

  await waitFor(() => expect(app.calls.some(call => call.method === "machine.list")).toBe(true));
  await new Promise(resolve => setTimeout(resolve, 20));
  fireEvent.contextMenu(rowOf("x"), { clientX: 120, clientY: 80 });

  return { app, labels: (app.shownMenus.at(-1)?.items ?? []).map(item => item.label).filter(label => label.startsWith("Move to ") && label !== "Move to Project" && label !== "Move to Later") };
};

it("mc89_menu_lists_other_reachable_machines", async () => {
  const onBox = await offered(agent("x", "done", "done", { machine: "box", worktree, has_conversation: true, engine: null }));

  expect(onBox.labels).toEqual(["Move to This Mac", "Move to lab"]);
  onBox.app.handlers["agent.move"] = () => agent("x", "done", "done");
  await onBox.app.pickMenu("Move to lab");
  await waitFor(() => expect(railCallsTo(onBox.app, "agent.move")).toEqual([{ id: "x", machine: "lab" }]));
  cleanup();
  expect((await offered(agent("x", "done", "done", { worktree, has_conversation: true, engine: null }))).labels).toEqual(["Move to box", "Move to lab"]);
  cleanup();
  expect((await offered(door("x", "done", "done", { worktree, has_conversation: true, engine: null }))).labels).toEqual([]);
  cleanup();
  expect((await offered(agent("x", "done", "done", { has_conversation: true, engine: null }))).labels).toEqual([]);
});
