import { createEffect, createRoot, flush } from "solid-js";
import { afterEach, expect, it, vi } from "vitest";
import type { Message } from "@contracts/message/Message";
import { connectEvents } from "../app/events";
import { connectProject } from "../state/connectedProject";
import { createNoteQueue } from "../state/noteQueue";
import { descendantsOf, railTopology } from "../state/railTopology";
import { createUnseen } from "../state/unseen";
import { createFakeApp } from "../testing/fakeApp";
import { agent, event, workstream } from "../testing/nodes";

const disposals: (() => void)[] = [];

afterEach(() => { disposals.splice(0).forEach(dispose => dispose()); vi.restoreAllMocks(); });

const rooted = <T>(run: () => T): T => createRoot(dispose => { disposals.push(dispose);

 return run(); });

const counted = (read: () => boolean | object | undefined) => {
  const runs = { count: 0 };

  rooted(() => createEffect(() => { read();

 return ++runs.count; }, () => {}));
  flush();

  return runs;
};

const message = (id: number, to: string): Message => ({ id, to, body: "n", from: { kind: "user", id: "user", parent: null }, kind: "note", replyTo: null, at: id, reason: null, status: "pending" });

it("re8934c_a_note_reruns_only_its_own_row", async () => {
  const app = createFakeApp();
  const events = await connectEvents(app);
  const notes = rooted(() => createNoteQueue(app, events, () => null));
  const a = counted(() => notes.full("a"));
  const b = counted(() => notes.rows("b"));

  app.emit(event({ name: "message.sent", data: message(1, "b") }));
  flush();

  expect([a.count, b.count]).toEqual([1, 2]);
});

it("re8934c_a_new_worktree_reruns_only_its_own_row", async () => {
  const app = createFakeApp();
  const worktree = { path: "/p/a", branch: "topic", base: "base", adopted: false };
  const first = agent("a", "working", "x", { worktree });
  app.handlers["rail.tree"] = () => [first, agent("b", "working", "x", { order: 1 })];
  app.handlers["agent.worktreeState"] = () => ({ ahead: 0, behind: 0, dirty: false });
  const connected = await connectProject(app, { path: "/p", name: "p" }, () => false, () => 0);

  rooted(() => connected.worktrees.watch(() => true));
  flush();
  const a = counted(() => connected.worktrees.read("a"));
  await vi.waitFor(() => expect(connected.worktrees.read("a")).toBeDefined());
  flush();
  const settled = a.count;

  app.handlers["rail.tree"] = () => [first, agent("c", "working", "x", { order: 2, worktree: { ...worktree, path: "/p/c" } })];
  app.emit(event({ name: "rail.changed" }));
  await vi.waitFor(() => expect(connected.worktrees.read("c")).toBeDefined());
  flush();

  expect(a.count).toBe(settled);
});

it("re8934c_one_topology_walks_a_subtree_once", () => {
  const nodes = [workstream("w"), agent("a", "working", "x", { parent: "w" })];
  const tree = railTopology(nodes);

  expect(descendantsOf(tree, "w")).toBe(descendantsOf(tree, "w"));
  expect(descendantsOf(railTopology(nodes.slice(0, 1)), "w")).toEqual([]);
});

it("re8934c_an_unread_read_scans_no_node_list", () => {
  const nodes = [workstream("w"), agent("a", "working", "x", { parent: "w" })];
  const unseen = rooted(() => createUnseen(() => nodes, () => null, () => false, { read: () => ({}), write: async () => null }));

  flush();
  const scans = [vi.spyOn(nodes, "find"), vi.spyOn(nodes, "some")];

  expect([unseen.of("a"), unseen.publicationAt("a")]).toEqual([false, null]);

  for (const scan of scans) expect(scan).not.toHaveBeenCalled();
});
