import { cleanup, fireEvent, screen, waitFor } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import { RpcError } from "../../app/seam";
import { todo } from "../../todos/testHarness";
import type { RailNode } from "@contracts/agent/RailNode";
import { agent, event, info, mode, workstream } from "../../testing/nodes";
import { mountRail, railCallsTo, rowOf, settled } from "../railFixture";
import { actions, gone, nextFrame, removeByKey } from "./u5991Harness";

const actor = { kind: "user", id: "user", parent: null } as const;

afterEach(cleanup);

const names = (count: number) => Array.from({ length: count }, (_, index) => `agent-${index}`);


it("u5991a_every_rail_action_renders_before_its_call_answers", async () => {
  for (const action of actions) {
    cleanup();
    const mounted = await action.mount();
    mounted.app.handlers[action.method] = () => new Promise<never>(() => undefined);
    mounted.app.handlers["rail.deletion"] = () => null;
    await settled();
    await action.prepare?.(mounted);
    await action.fire(mounted);
    await nextFrame();
    action.shown(mounted);
    expect(screen.queryByRole("progressbar"), action.name).toBeNull();
    await waitFor(() => expect(railCallsTo(mounted.app, action.method), action.name).toEqual([action.call]));
  }
});

it("u5991b_ten_removals_and_an_undo_reach_the_daemon_once_in_order", async () => {
  const all = names(10);
  const { app, connected } = await mountRail(all.map(name => agent(name, "done", "finished", { terminal_id: null })));
  const undo = connected.drafts.undo;
  const finish: (() => void)[] = [];

  app.handlers["rail.remove"] = ({ id, operation }) => new Promise(resolve => {
    finish.push(() => resolve({ removed: [], kept: [], deletion: { project: "p", id, operation: operation!, restored: false } }));
  });

  app.handlers["rail.deletion"] = () => null;
  app.handlers["rail.restore"] = ({ project, operation }) => ({ removed: [], kept: [], deletion: { project, id: "x", operation, restored: true } });
  await settled();
  const removals = all.map(name => undo.removeRail(name, name, "rail"));
  const restored = undo.undo("rail");

  for (let index = 0; index < all.length; index++) {
    await waitFor(() => expect(finish).toHaveLength(index + 1));
    expect(railCallsTo(app, "rail.remove")).toHaveLength(index + 1);
    expect(app.calls.filter(call => call.method === "rail.restore")).toHaveLength(0);
    finish[index]!();
  }

  await Promise.all([...removals, restored]);
  // SAFETY: every rail.remove call carries the `id` the handler above reads.
  expect(removedIds(app)).toEqual(all);
  expect(app.calls.filter(call => call.method === "rail.restore")).toHaveLength(1);
});

it.each([["refused", new RpcError(-32003, "Cannot remove: refused")], ["timed out", new Error("Request timed out")], ["gone", new Error("Daemon gone")]] as const)("u5991c_a_failed_call_returns_the_row_with_the_failure_text_%s", async (_name, failure) => {
  const { app } = await mountRail([agent("first", "done", "finished", { terminal_id: null }), agent("second", "done", "finished", { terminal_id: null })]);

  app.handlers["rail.remove"] = () => { throw failure; };

  app.handlers["rail.deletion"] = () => null;
  await settled();
  removeByKey("first");
  await screen.findByText(failure.message);
  expect(rowOf("first")).toBeTruthy();
});

// SAFETY: every rail.remove call in these tests carries the `id` of the row removed.
const removedIds = (app: Awaited<ReturnType<typeof mountRail>>["app"]) => railCallsTo(app, "rail.remove").map(call => (call as { id: string }).id);

const removeWorkstream = async (app: Awaited<ReturnType<typeof mountRail>>["app"], name: string) => {
  fireEvent.contextMenu(rowOf(name));
  await app.pickMenu("Remove");
};

it("u5991c_a_failed_workstream_call_returns_it_with_its_children_and_queued_actions_run_after", async () => {
  const { app } = await mountRail([workstream("chosen"), workstream("child", { parent: "chosen" }), agent("other", "done", "finished", { terminal_id: null })]);
  const { promise: queued, resolve: release } = Promise.withResolvers<void>();

  app.handlers["rail.remove"] = async ({ id }) => {
    if (id === "chosen") throw new RpcError(-32003, "Cannot remove: refused");
    await queued;

    return { removed: [], kept: [] };
  };

  app.handlers["rail.deletion"] = () => null;
  await settled();
  await screen.findByText("child", { selector: ".name" });
  await removeWorkstream(app, "chosen");
  await screen.findByText("Cannot remove: refused");
  removeByKey("other");
  expect(rowOf("chosen")).toBeTruthy();
  await screen.findByText("child", { selector: ".name" });
  release();
  await waitFor(() => expect(removedIds(app)).toEqual(["chosen", "other"]));
  expect(gone("other")).toBe(true);
});

it("u4461_a_running_child_asks_before_the_optimistic_removal", async () => {
  const { app } = await mountRail([
    workstream("chosen"),
    agent("running", "working", "busy", { parent: "chosen" }),
    agent("clean", "done", "finished", { parent: "chosen", terminal_id: null, worktree: null }),
  ], [info("live-shell", { owner: "chosen" })]);

  app.handlers["todo.list"] = () => [todo(1, { home: "chosen" })];
  app.handlers["pad.list"] = () => [];
  app.emit(event({ name: "todo.updated", data: todo(1, { home: "chosen" }) }));
  app.emit(event({ name: "pad.changed", data: { name: "n" } }));
  await settled();
  const never = () => new Promise<never>(() => undefined);
  app.handlers["todo.list"] = never;
  app.handlers["pad.list"] = never;
  await removeWorkstream(app, "chosen");
  await waitFor(() => expect(app.answerRemoval).toBeTypeOf("function"));
  expect(rowOf("chosen")).toBeTruthy();
  expect(rowOf("running")).toBeTruthy();
  expect(app.removalQuestions[0]?.message).toContain("running");
  app.answerRemoval!("cancel");
  await waitFor(() => expect(document.activeElement).toBe(rowOf("chosen")));
  expect(railCallsTo(app, "rail.remove")).toEqual([]);
});

it("u5991a_a_clean_workstream_leaves_in_the_next_frame_while_its_call_is_pending", async () => {
  const { app } = await mountRail([workstream("chosen"), workstream("child", { parent: "chosen" })]);
  app.handlers["rail.remove"] = () => new Promise<never>(() => undefined);
  await settled();
  await screen.findByText("child", { selector: ".name" });
  await removeWorkstream(app, "chosen");
  await waitFor(() => expect(gone("chosen")).toBe(true));
  expect(gone("child")).toBe(true);
  await waitFor(() => expect(railCallsTo(app, "rail.remove")).toHaveLength(1));
});

const folder = { path: "/p/probe", branch: "probe", adopted: false, base: "main" };

it("ia8643d_a_worktree_agent_row_leaves_before_its_call_answers", async () => {
  const { app } = await mountRail([agent("probe", "done", "finished", { worktree: folder })], []);
  app.handlers["rail.remove"] = () => new Promise<never>(() => undefined);
  fireEvent.contextMenu(rowOf("probe"));
  await app.pickMenu("Remove");
  await waitFor(() => expect(railCallsTo(app, "rail.remove")).toEqual([{ id: "probe", operation: expect.any(String) }]));
  await nextFrame();
  expect(gone("probe")).toBe(true);
});

const unsavedWork = () => [
  agent("running", "working", "busy", { worktree: folder, order: 0 }),
  agent("ended", "done", "finished", { worktree: folder, order: 1, terminal_id: null }),
  agent("pair-a", "done", "finished", { worktree: folder, order: 2, terminal_id: null }),
  agent("pair-b", "working", "busy", { worktree: folder, order: 3 }),
];

it("af8717a_removing_an_agent_with_unsaved_work_asks_nothing", async () => {
  const { app } = await mountRail(unsavedWork());
  const removedRows = new Set<string>();
  const tree = app.handlers["rail.tree"]!;
  app.handlers["rail.tree"] = async params => (await tree(params)).filter(node => !removedRows.has(node.id));

  app.handlers["rail.remove"] = ({ id }) => {
    removedRows.add(id);

    return { removed: [], kept: [] };
  };

  app.handlers["rail.removeSelection"] = () => new Promise<never>(() => undefined);

  app.handlers["agent.worktreeState"] = () => { throw new Error("the removal reads no folder"); };

  await settled();

  removeByKey("running");
  await nextFrame();
  expect(gone("running")).toBe(true);
  await waitFor(() => expect(removedIds(app)).toEqual(["running"]));
  expect(app.questions).toEqual([]);

  cleanup();
  removedRows.clear();
  const again = await mountRail(unsavedWork());
  again.app.handlers["rail.remove"] = () => new Promise<never>(() => undefined);
  again.app.handlers["rail.removeSelection"] = () => new Promise<never>(() => undefined);
  await settled();
  removeByKey("ended");
  await nextFrame();
  expect(gone("ended")).toBe(true);
  await waitFor(() => expect(railCallsTo(again.app, "rail.remove")).toHaveLength(1));
  cleanup();
  const pair = await mountRail(unsavedWork());
  pair.app.handlers["rail.removeSelection"] = () => new Promise<never>(() => undefined);
  await settled();

  fireEvent.click(rowOf("pair-a"));
  fireEvent.click(rowOf("pair-b"), { metaKey: true });
  await waitFor(() => expect(document.querySelectorAll(".rail-row[data-selected]")).toHaveLength(2));
  rowOf("pair-a").focus();
  fireEvent.keyDown(rowOf("pair-a"), { key: "Backspace", code: "Backspace", metaKey: true, shiftKey: true });
  await nextFrame();
  expect(gone("pair-a") && gone("pair-b")).toBe(true);
  await waitFor(() => expect(railCallsTo(pair.app, "rail.removeSelection")).toHaveLength(1));
  expect(pair.app.questions).toEqual([]);
  expect(pair.app.removalQuestions).toEqual([]);
  expect(screen.queryByRole("progressbar")).toBeNull();
});

it("af8717h_removing_unsaved_work_shows_nothing_and_undo_returns_it", async () => {
  const gonerIds = new Set<string>();
  const { app, connected } = await mountRail([agent("probe", "done", "finished", { worktree: folder, terminal_id: null })]);
  const tree = app.handlers["rail.tree"]!;
  const answer = Promise.withResolvers<void>();
  app.handlers["rail.tree"] = async params => (await tree(params)).filter(node => !gonerIds.has(node.id));

  app.handlers["rail.remove"] = async ({ id, operation }) => {
    await answer.promise;
    gonerIds.add(id);

    // SAFETY: the fake Daemon's receipt carries only the fields the App reads; its `restoration` is opaque to the App.
    return { removed: [], kept: [], deletion: { project: "p", id, operation: operation!, restored: false, restoration: {} } } as never;
  };

  app.handlers["rail.deletion"] = () => null;
  app.handlers["rail.restore"] = ({ project, operation }) => {
    gonerIds.clear();

    // SAFETY: as above, a fake receipt with the fields the App reads.
    return { removed: [], kept: [], deletion: { project, id: "probe", operation, restored: true, restoration: {} } } as never;
  };

  await settled();
  removeByKey("probe");
  await nextFrame();
  expect(gone("probe")).toBe(true);
  expect(app.questions).toEqual([]);
  answer.resolve();
  await waitFor(() => expect(connected.drafts.undo.available("rail")).toBe(true));
  await new Promise(resolve => setTimeout(resolve, 50));
  void connected.drafts.undo.undo("rail");
  await waitFor(() => expect(railCallsTo(app, "rail.restore")).toHaveLength(1));
  await waitFor(() => expect(rowOf("probe")).toBeTruthy());
});

const landed = {
  "new Agent": base => [...base, agent("made", "working", "starting", { order: 1 })],
  "new Workstream": base => [...base, workstream("made", { order: 1 })],
  "new Mode": base => [...base, mode("made", "Look", { name: "Review", order: 1 })],
  "make Workstream": base => [workstream("made", { order: 0 }), ...base.map(node => ({ ...node, parent: "made" }))],
} satisfies Record<string, (base: RailNode[]) => RailNode[]>;

const arrivals = ["event before reply", "event after reply", "no event"] as const;

// SAFETY: `Object.keys` of a literal returns exactly its keys.
const kinds = Object.keys(landed) as (keyof typeof landed)[];

it.each(kinds.flatMap(name => arrivals.map(arrival => [name, arrival] as const)))("u5991f_the_rail_never_draws_a_new_row_twice_%s_%s", async (name, arrival) => {
  const action = actions.find(each => each.name === name)!;
  const mounted = await action.mount();
  const base = await mounted.app.handlers["rail.tree"]!(null);
  const answer = Promise.withResolvers<void>();
  let tree = base;
  const counts: number[] = [];

  const frame = async () => {
    await nextFrame();
    counts.push(mounted.rail.nodes.length);
  };

  mounted.app.handlers["rail.tree"] = () => tree;
  mounted.app.handlers["agent.setModePrompt"] = () => null;
  // SAFETY: the fake reply carries only the fields the App reads from the made row, which these methods' results share.
  mounted.app.handlers[action.method] = (async () => {
    await answer.promise;

    return tree.find(node => node.id === "made");
  }) as never;
  await settled();
  await action.fire(mounted);
  await frame();
  tree = landed[name](base);

  if (arrival === "event before reply") {
    mounted.app.emit({ name: "rail.changed", actor });
    await frame();
    answer.resolve();
    await frame();
  } else {
    answer.resolve();
    await frame();

    if (arrival === "event after reply") {
      mounted.app.emit({ name: "rail.changed", actor });
      await frame();
    }
  }

  await mounted.rail.settled();
  await frame();
  expect(counts.every(count => count === base.length + 1), `${counts}`).toBe(true);
});
