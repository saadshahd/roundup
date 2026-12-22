import { createRoot, createSignal, flush, untrack } from "solid-js";
import { afterEach, expect, it, vi } from "vitest";
import { waitFor } from "@solidjs/testing-library";
import type { WorktreeState } from "@contracts/agent/WorktreeState";
import { createFakeApp } from "../testing/fakeApp";
import { agent, doorOf } from "../testing/nodes";
import { connectProject } from "./connectedProject";
import { createWorktreeState } from "./worktrees";

const disposals: (() => void)[] = [];

afterEach(() => disposals.splice(0).forEach((dispose) => dispose()));

const worktree = { path: "/p/a", branch: "topic", base: "base", adopted: false };

const facts: WorktreeState = { ahead: 7, behind: 2, dirty: true, ci: { state: "failed", stale: true }, pr: { number: 42, stale: true } };

it("u2556d_both_views_share_facts_and_identity", async () => {
  const app = createFakeApp();
  app.handlers["rail.tree"] = () => [agent("a", "working", "busy", { worktree: { ...worktree } })];
  let finish!: (state: WorktreeState) => void;
  app.handlers["agent.worktreeState"] = () => new Promise((resolve) => { finish = resolve; });
  const connected = await connectProject(app, { path: "/p", name: "p" }, () => false, () => 0);
  await connected.rail.settled();
  createRoot((dispose) => { disposals.push(dispose); connected.worktrees.watch(() => true); });
  flush();
  const first = connected.worktrees.refresh("a");
  const second = connected.worktrees.refresh("a");
  flush();
  expect(app.calls.filter((call) => call.method === "agent.worktreeState")).toHaveLength(1);
  finish(facts);
  expect(await Promise.all([first, second])).toEqual([{ failure: null, state: facts }, { failure: null, state: facts }]);
  await waitFor(() => expect(connected.worktrees.read("a")).toEqual({ failure: null, state: facts }));
});

async function connectWithExit(app: ReturnType<typeof createFakeApp>) {
  const [exit, end] = createSignal<{ code: number } | null>(null);
  const daemonExit: () => { code: number } | null = exit;
  const connected = await connectProject(app, { path: "/p", name: "p" }, () => false, () => 0, daemonExit);
  await connected.rail.settled();

  return { connected, exit, end };
}

it.each(["path", "branch", "base", "remove", "switch", "close", "exit"].flatMap((change) =>
  ["initial", "refresh"].flatMap((request) => ["success", "failure"].map((outcome) => ({ change, request, outcome }))),
))("u2556b_late_results_do_not_cross_identity: $change / $request / $outcome", async ({ change, request, outcome }) => {
  const app = createFakeApp();
  let tree = [agent("a", "working", "busy", { worktree: { ...worktree } })];
  app.handlers["rail.tree"] = () => tree;
  const replies: { resolve: (state: WorktreeState) => void; reject: (error: Error) => void }[] = [];
  app.handlers["agent.worktreeState"] = () => new Promise((resolve, reject) => { replies.push({ resolve, reject }); });
  const [visible, show] = createSignal(true);
  const { connected, exit, end } = await connectWithExit(app);
  const worktrees = createWorktreeState(app, connected.rail, connected.events, exit);

  const stop = createRoot((dispose) => {
    worktrees.watch(visible);

    return dispose;
  });

  disposals.push(stop);
  flush();

  if (request === "refresh") {
    replies[0]!.resolve(facts);
    await worktrees.refresh("a");
  }

  const first = worktrees.refresh("a");
  const second = worktrees.refresh("a");
  const count = request === "initial" ? 1 : 2;
  expect(app.calls.filter((call) => call.method === "agent.worktreeState").map((call) => call.params)).toEqual(Array.from({ length: count }, () => ({ id: "a" })));

  if (change === "close") stop();
  else if (change === "exit") end({ code: 1 });
  else if (change === "switch") show(false);
  else {
    tree = change === "remove" ? [] : [agent("a", "working", "busy", { worktree: { ...worktree, [change]: "replacement" } })];
    await connected.rail.refresh();
  }

  flush();
  const pending = replies[count - 1]!;

  if (outcome === "success") pending.resolve(facts);
  else pending.reject(new Error("worktree_missing: /p/a"));

  const expected = outcome === "success" ? { failure: null, state: facts } : { failure: "worktree_missing: /p/a" };
  expect(await Promise.all([first, second])).toEqual([expected, expected]);
  expect(worktrees.read("a")).toBeUndefined();

  if (["close", "exit", "switch", "remove"].includes(change)) {
    flush();
    expect(replies).toHaveLength(count);
  } else {
    expect(replies).toHaveLength(count + 1);
    expect(app.calls.filter((call) => call.method === "agent.worktreeState").map((call) => call.params)).toEqual(Array.from({ length: count + 1 }, () => ({ id: "a" })));
    replies[count]!.resolve({ ahead: 1, behind: 0, dirty: false });
    await waitFor(() => expect(worktrees.read("a")).toEqual({ failure: null, state: { ahead: 1, behind: 0, dirty: false } }));
  }
});

it.each(["success", "failure"])("u2556b_reopening_does_not_reuse_the_previous_owners_reply: %s", async (outcome) => {
  const app = createFakeApp();
  app.handlers["rail.tree"] = () => [agent("a", "working", "busy", { worktree: { ...worktree } })];
  const replies: { resolve: (state: WorktreeState) => void; reject: (error: Error) => void }[] = [];
  app.handlers["agent.worktreeState"] = () => new Promise((resolve, reject) => { replies.push({ resolve, reject }); });
  const connection = await connectProject(app, { path: "/p", name: "p" }, () => false, () => 0);
  await connection.rail.settled();
  const first = createWorktreeState(app, connection.rail, connection.events, () => null);

  const stop = createRoot((dispose) => {
    first.watch(() => true);

    return dispose;
  });

  flush();
  const pending = first.refresh("a");
  stop();
  const replacement = await connectProject(app, { path: "/p", name: "p" }, () => false, () => 0);
  await replacement.rail.settled();
  const second = createWorktreeState(app, replacement.rail, replacement.events, () => null);
  createRoot((dispose) => { disposals.push(dispose); second.watch(() => true); });
  flush();

  if (outcome === "success") replies[0]!.resolve(facts);
  else replies[0]!.reject(new Error("old connection read failed"));
  expect(await pending).toEqual(outcome === "success" ? { failure: null, state: facts } : { failure: "old connection read failed" });
  expect(app.calls.filter((call) => call.method === "agent.worktreeState").map((call) => call.params)).toEqual([{ id: "a" }, { id: "a" }]);
  expect(second.read("a")).toBeUndefined();
  replies[1]!.resolve({ ahead: 3, behind: 0, dirty: false });
  await waitFor(() => expect(second.read("a")).toEqual({ failure: null, state: { ahead: 3, behind: 0, dirty: false } }));
});

it("u2556b_failure_is_contained_and_the_next_refresh_recovers", async () => {
  const app = createFakeApp();
  app.handlers["rail.tree"] = () => [agent("a", "working", "busy", { worktree: { ...worktree } }), agent("b", "done", "finished", { worktree: { ...worktree, path: "/p/b" } }), agent("plain", "idle", "ready")];
  let failed = true;
  app.handlers["agent.worktreeState"] = ({ id }) => {
    if (id === "a" && failed) throw new Error("worktree_missing: /p/a");

    return facts;
  };

  const connected = await connectProject(app, { path: "/p", name: "p" }, () => false, () => 0);

  await connected.rail.settled();
  createRoot((dispose) => { disposals.push(dispose); connected.worktrees.watch(() => true); });
  flush();
  await waitFor(() => expect(connected.worktrees.read("a")).toEqual({ failure: "worktree_missing: /p/a" }));
  expect(connected.worktrees.read("b")).toEqual({ failure: null, state: facts });
  expect(app.calls.filter((call) => call.method === "agent.worktreeState").map((call) => call.params)).toEqual([{ id: "a" }, { id: "b" }, ...Array.from({ length: 4 }, () => ({ id: "a" }))]);
  failed = false;
  await connected.worktrees.refresh("a");
  await waitFor(() => expect(connected.worktrees.read("a")).toEqual({ failure: null, state: facts }));
});

it.each(["unwatched", "plain", "missing", "hidden", "closed", "exited"])("s3806b_refresh_refuses_an_unavailable_entry: %s", async (cause) => {
  const app = createFakeApp();
  app.handlers["rail.tree"] = () => [agent("a", "working", "busy", { worktree: { ...worktree } }), agent("plain", "idle", "ready")];
  app.handlers["agent.worktreeState"] = () => facts;
  const [visible, show] = createSignal(true);
  const { connected, exit, end } = await connectWithExit(app);

  const stop = createRoot((dispose) => {
    if (cause !== "unwatched") connected.worktrees.watch(visible);

    return dispose;
  });

  disposals.push(stop);
  flush();

  if (cause === "hidden") show(false);
  else if (cause === "closed") stop();
  else if (cause === "exited") end({ code: 1 });
  flush();
  const before = app.calls.length;
  const id = cause === "plain" || cause === "missing" ? cause : "a";
  expect(await connected.worktrees.refresh(id)).toEqual({ failure: expect.stringMatching(/\S/) });
  expect(app.calls).toHaveLength(before);
});

it("u5643c_unchanged_refreshes_do_not_reconcile_rail", async () => {
  const app = createFakeApp();
  app.handlers["rail.tree"] = () => [agent("a", "working", "busy", { worktree: { ...worktree } }), agent("plain", "idle", "ready")];
  app.handlers["agent.worktreeState"] = () => facts;
  const connected = await connectProject(app, { path: "/p", name: "p" }, () => false, () => 0);
  await connected.rail.settled();
  let traversals = 0;
  let identityReads = 0;

  const rail = { ...connected.rail, get nodes() {
    traversals++;

    return connected.rail.nodes.map(node => ({
      ...untrack(() => ({ ...node })),
      get id() {
        identityReads++;

        return node.id;
      },
      get worktree() {
        identityReads++;
        const identity = doorOf(node)?.worktree ?? null;

        return identity === null ? null : {
          get path() {
            identityReads++;

            return identity.path;
          },
          get branch() {
            identityReads++;

            return identity.branch;
          },
          get base() {
            identityReads++;

            return identity.base;
          },
          adopted: false,
        };
      },
    }));
  } };

  const state = createWorktreeState(app, rail, connected.events, () => null);
  const before = app.calls.length;
  createRoot(dispose => { disposals.push(dispose); state.watch(() => true); });
  flush();
  await waitFor(() => expect(state.read("a")).toEqual({ failure: null, state: facts }));
  traversals = 0;
  identityReads = 0;
  const stringify = vi.spyOn(JSON, "stringify");

  for (let round = 0; round < 3; round++) {
    flush();
    await state.refresh("a");
    state.read("a");
    state.read("plain");
  }

  const counts = { traversals, identityReads, serializations: stringify.mock.calls.length };
  stringify.mockRestore();
  expect(counts).toEqual({ traversals: 0, identityReads: 0, serializations: 0 });
  expect(app.calls.slice(before).map(call => ({ method: call.method, params: call.params }))).toEqual(Array.from({ length: 4 }, () => ({ method: "agent.worktreeState", params: { id: "a" } })));
});

it.each(["id", "presence", "path", "branch", "base", "name", "status"] as const)("u5643c_relevant_rail_changes_reconcile_once_%s", async (change) => {
  const app = createFakeApp();
  let tree = [agent("a", "working", "busy", { worktree: { ...worktree } })];
  app.handlers["rail.tree"] = () => tree;
  let ahead = 7;
  app.handlers["agent.worktreeState"] = () => ({ ...facts, ahead });
  const connected = await connectProject(app, { path: "/p", name: "p" }, () => false, () => 0);
  await connected.rail.settled();
  let reconciliations = 0;

  const rail = { ...connected.rail, get nodes() {
    reconciliations++;

    return connected.rail.nodes;
  } };

  const state = createWorktreeState(app, rail, connected.events, () => null);
  const before = app.calls.length;
  createRoot(dispose => { disposals.push(dispose); state.watch(() => true); });
  flush();
  await waitFor(() => expect(state.read("a")).toEqual({ failure: null, state: facts }));
  const previous = state.read("a");
  reconciliations = 0;
  ahead = 11;
  const nextWorktree = { ...worktree };

  if (change === "path" || change === "branch" || change === "base") nextWorktree[change] = "replacement";
  tree = [agent(change === "id" ? "replacement" : "a", change === "status" ? "done" : "working", "busy", {
    name: change === "name" ? "renamed" : tree[0]!.name,
    worktree: change === "presence" ? null : nextWorktree,
  })];
  await connected.rail.refresh();
  const relevant = change !== "name" && change !== "status";
  const count = reconciliations;
  const id = change === "id" ? "replacement" : "a";

  if (change === "presence") expect(state.read(id)).toBeUndefined();
  else if (relevant) await waitFor(() => expect(state.read(id)).toEqual({ failure: null, state: { ...facts, ahead: 11 } }));
  else expect(state.read(id)).toBe(previous);
  expect(count).toBe(relevant ? 1 : 0);
  expect(app.calls.slice(before).filter(call => call.method !== "message.reconcileWork").map(call => ({ method: call.method, params: call.params }))).toEqual(relevant && change !== "presence" ? [{ method: "agent.worktreeState", params: { id: "a" } }, { method: "rail.tree", params: null }, { method: "agent.worktreeState", params: { id } }] : [{ method: "agent.worktreeState", params: { id: "a" } }, { method: "rail.tree", params: null }]);
});
