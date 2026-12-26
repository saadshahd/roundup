import { cleanup, fireEvent, screen, waitFor, within } from "@solidjs/testing-library";
import { createEffect, createRoot } from "solid-js";
import { afterEach, expect, it } from "vitest";
import { RpcError } from "../../app/seam";
import { agent, mode, workstream, doorOf } from "../../testing/nodes";
import { callsTo, mountRailAndPane } from "../../terminal/paneHarness";
import { copy } from "../copy";
import { chooseAction, chooseFooter, itemOf, mountRail, railCallsTo, resumeRow, rowOf, settled } from "../railFixture";
import { notices } from "../../testing/notices";
import type { RailNode } from "@contracts/agent/RailNode";

afterEach(cleanup);

type Mounted = Awaited<ReturnType<typeof mountRail>>;

const never = () => new Promise<never>(() => undefined);

const startingOf = (mounted: Mounted, id: string) => doorOf(mounted.rail.nodes.find(node => node.id === id))?.status?.label === "starting";

const chord = (key: string) => fireEvent.keyDown(document, { key, metaKey: true });

const exited = (id: string) => agent(id, "done", "finished", { terminal_id: null, can_resume: true });

const launches: [string, (mounted: Mounted) => Promise<string>][] = [
  ["resume", async mounted => {
    mounted.app.handlers["agent.resume"] = never;
    resumeRow("old");

    return "old";
  }],
  ["resume with a mode", async mounted => {
    mounted.app.handlers["agent.resume"] = never;
    await chooseAction(mounted.app, "live", copy.skipPermissions);

    return "live";
  }],
  ["restart", async mounted => {
    mounted.app.handlers["agent.restartMode"] = never;
    fireEvent.click(within(rowOf("mode")).getByRole("button", { name: "Restart" }));

    return "mode";
  }],
  ["start door", async mounted => {
    mounted.app.handlers["rail.startDoor"] = never;
    void mounted.rail.startDoor("ws");
    await settled();

    return "ws";
  }],
];

it.each(launches)("u6000a_every_launch_renders_starting_before_its_call_answers_%s", async (_name, fire) => {
  const mounted = await mountRail([exited("old"), agent("live", "working", "busy", { has_conversation: true }), workstream("ws"), mode("mode", "go")]);
  await settled();
  const id = await fire(mounted);

  await waitFor(() => expect(startingOf(mounted, id)).toBe(true));
});

it("u6000a_every_launch_renders_starting_before_its_call_answers_new_agent", async () => {
  const mounted = await mountRail([workstream("ws")]);
  mounted.app.handlers["agent.spawn"] = never;
  await settled();
  chord("n");

  await waitFor(() => expect(itemOf(copy.newAgent).getAttribute("aria-label")).toContain("starting"));
});

it("u6000b_starting_stays_until_the_daemon_reports_a_later_status", async () => {
  const tree = [exited("old")];
  const mounted = await mountRail(tree);
  let answer!: () => void;

  mounted.app.handlers["agent.resume"] = () => new Promise(resolve => { answer = () => resolve(tree[0]!); });
  await settled();
  resumeRow("old");
  await waitFor(() => expect(startingOf(mounted, "old")).toBe(true));
  tree[0] = agent("old", "working", "starting", { terminal_id: "t-old" });
  answer();
  await waitFor(() => expect(railCallsTo(mounted.app, "rail.tree").length).toBeGreaterThan(1));
  await settled();
  expect(startingOf(mounted, "old")).toBe(true);
  tree[0] = agent("old", "working", "working", { terminal_id: "t-old" });
  await mounted.rail.refresh();
  expect(itemOf("old").getAttribute("aria-label")).toContain("working");
  expect(startingOf(mounted, "old")).toBe(false);
});

it.each([
  ["refused", new RpcError(-32003, "Cannot start: refused")],
  ["timed out", new RpcError(-32005, "Cannot start: timed out")],
  ["Daemon gone", new Error("the Daemon is gone")],
] as const)("u6000c_a_refused_start_shows_the_failure_text_and_retry_without_starting_%s", async (_name, failure) => {
  const mounted = await mountRail([exited("old")]);

  mounted.app.handlers["agent.resume"] = () => {
    if (!(failure instanceof RpcError)) mounted.app.handlers["rail.tree"] = () => { throw failure; };

    throw failure;
  };

  await settled();
  resumeRow("old");
  await screen.findByText(failure instanceof RpcError ? failure.message : copy.resumeOutcomeUnknownTheDaemonMayHaveResumed);
  expect(rowOf("old")).toBeTruthy();
  expect(startingOf(mounted, "old")).toBe(false);
});

it.each([
  ["an abort error", Object.assign(new Error("aborted"), { name: "AbortError" }), 0],
  ["a not found", new RpcError(-32001, "no agent old"), 1],
] as const)("u6000c_an_abort_error_is_silent_and_a_not_found_refreshes_%s", async (_name, failure, refreshes) => {
  const mounted = await mountRail([exited("old")]);

  mounted.app.handlers["agent.resume"] = () => { throw failure; };

  await settled();

  const before = railCallsTo(mounted.app, "rail.tree").length;

  resumeRow("old");
  await waitFor(() => expect(railCallsTo(mounted.app, "rail.tree").length).toBe(before + refreshes));
  await settled();

  expect(railCallsTo(mounted.app, "rail.tree").length).toBe(before + refreshes);
  expect(notices("alert")).toEqual([]);
});

it("u6000b_no_row_shows_starting_after_the_program_is_up_or_a_failure", async () => {
  const mounted = await mountRail([workstream("ws")]);

  mounted.app.handlers["agent.spawn"] = () => { throw new RpcError(-32602, "refused"); };

  await settled();
  chord("n");
  await screen.findByText(/refused/);
  expect(mounted.rail.nodes.some(node => doorOf(node)?.status?.label === "starting")).toBe(false);
});

it("u6000d_launches_fired_while_one_is_pending_all_reach_the_daemon_in_order", async () => {
  const mounted = await mountRail([workstream("ws"), exited("old"), exited("other")]);
  const launched = () => mounted.app.calls.map(call => call.method).filter(method => method === "agent.spawn" || method === "agent.resume");

  mounted.app.handlers["agent.spawn"] = never;
  mounted.app.handlers["agent.resume"] = never;
  await settled();
  chord("n");
  chord("n");
  await waitFor(() => expect(railCallsTo(mounted.app, "agent.spawn")).toHaveLength(2));
  resumeRow("old");
  resumeRow("other");
  mounted.rail.select("old");
  chord("n");

  await waitFor(() => expect(launched()).toEqual(["agent.spawn", "agent.spawn", "agent.resume", "agent.resume", "agent.spawn"]));
  expect(railCallsTo(mounted.app, "agent.resume")).toEqual([expect.objectContaining({ id: "old" }), expect.objectContaining({ id: "other" })]);
  expect(screen.getAllByRole("treeitem").filter(row => row.getAttribute("aria-label")?.startsWith(copy.newAgent)).length).toBe(3);
});

it("u6000a_a_starting_door_row_no_longer_reads_door_stopped", async () => {
  const mounted = await mountRail([workstream("ws", { waiting: 3 })]);

  mounted.app.handlers["rail.startDoor"] = never;
  await settled();
  expect((rowOf("ws").querySelector(".row-state [role=img]")?.getAttribute("aria-label") ?? "")).toContain("Door stopped");
  void mounted.rail.startDoor("ws");

  await waitFor(() => expect(startingOf(mounted, "ws")).toBe(true));
  expect((rowOf("ws").querySelector(".row-state [role=img]")?.getAttribute("aria-label") ?? "")).not.toContain("Door stopped");
});

it("u6000a_every_launch_renders_starting_before_its_call_answers_new_workstream", async () => {
  const mounted = await mountRail([]);

  mounted.app.handlers["rail.createWorkstream"] = never;
  await settled();
  await chooseFooter("Workstream");

  await waitFor(() => expect(mounted.rail.nodes.some(node => node.kind === "workstream" && node.status?.label === "starting")).toBe(true));
});

it("u6000a_a_launching_row_shows_starting_in_the_pane_and_for_a_workstream_that_is_not_selected", async () => {
  const { app, connected } = await mountRailAndPane([workstream("ws"), workstream("other")]);

  app.handlers["rail.startDoor"] = never;
  connected.rail.select("ws");
  void connected.rail.startDoor("ws");
  void connected.rail.startDoor("other");

  await screen.findByText(copy.startingDoor("ws"));
  expect(doorOf(connected.rail.nodes.find(node => node.id === "other"))?.status?.label).toBe("starting");
});

const spawning = async () => {
  const keep = agent("keep", "idle", "");
  const other = agent("other", "idle", "");
  const made = agent("made", "idle", "", { terminal_id: null });
  const { app, connected } = await mountRailAndPane([keep, other]);
  const { rail } = connected;
  let nodes = [keep, other];
  let settle!: (answer: () => RailNode) => void;

  app.handlers["rail.tree"] = () => nodes;
  app.handlers["agent.spawn"] = () => new Promise<RailNode>((resolve, reject) => { settle = answer => { try { resolve(answer()); } catch (error) { reject(error); } }; });
  rail.select("keep");
  await settled();

  const sent = () => waitFor(() => expect(callsTo(app, "agent.spawn")).toHaveLength(1));

  return {
    rail,
    sent,
    reply: async () => { await sent(); nodes = [keep, other, made]; settle(() => made); },
    refuse: async () => { await sent(); settle(() => { throw new RpcError(-32602, "refused"); }); },
  };
};

const startingRow = (rail: { nodes: readonly RailNode[]; selected(): string | null }) =>
  rail.nodes.find(node => node.id === rail.selected() && doorOf(node)?.status?.label === "starting");

it("u6000f_the_selection_moves_to_the_daemon_id_without_a_gap", async () => {
  const { rail, reply } = await spawning();
  const seen: (string | null)[] = [];

  createRoot(() => createEffect(rail.selected, id => { seen.push(id); }));
  chord("n");
  await reply();
  await waitFor(() => expect(rail.selected()).toBe("made"));
  expect(seen.slice(seen.findIndex(id => id !== "keep")).every(id => id === "made" || id?.startsWith("provisional-"))).toBe(true);
});

it("u6000f_a_failed_spawn_returns_the_selection_to_the_previous_row", async () => {
  const { rail, refuse } = await spawning();

  chord("n");
  expect(startingRow(rail)).toBeDefined();
  await refuse();
  await screen.findByText(/refused/);
  expect(rail.selected()).toBe("keep");
});

it("u6000f_a_row_picked_while_the_new_agent_starts_stays_selected", async () => {
  const { rail, sent, reply } = await spawning();

  chord("n");
  await sent();
  rail.select("other");
  await reply();
  await settled();
  expect(rail.selected()).toBe("other");
});
