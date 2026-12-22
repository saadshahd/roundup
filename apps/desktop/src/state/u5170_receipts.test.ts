import { createRoot } from "solid-js";
import { expect, it } from "vitest";
import type { AppSeam } from "../app/seam";
import { createFakeApp } from "../testing/fakeApp";
import { createTodoUndo } from "./undo";

type Params = { operation: string };

type Reply = object | null;

const harness = () => {
  const calls: string[] = [];
  const answers = new Map<string, (params: Params) => Promise<Reply> | Reply>();

  const rpc = async (method: string, params: Params): Promise<Reply> => {
    calls.push(method);
    const answer = answers.get(method);

    if (answer) return answer(params);

    switch (method) {
      case "daemon.ping": return { projectKey: "p" };
      case "todo.delete": return { operation: params.operation, deleted: [1], missing: [], state: "deleted" };
      case "rail.remove": return { deletion: { operation: "o", project: "p", restored: false } };
      default: return null;
    }
  };

  // SAFETY: the todoUndo under test sends only the methods answered above or by `answer`, each with a keyed `operation`.
  const app: AppSeam = { ...createFakeApp(), rpc: rpc as never };
  const undo = createRoot(() => createTodoUndo());
  undo.reconnect(app);

  return { undo, calls, answer: (method: string, reply: (params: Params) => Promise<Reply> | Reply) => { answers.set(method, reply); } };
};

const restored = (params: Params): Reply => ({ operation: params.operation, deleted: [1], missing: [], state: "restored", restoration: "r" });

it("u5170c_a_lost_acknowledgement_never_applies_twice", async () => {
  const { undo, calls, answer } = harness();
  await undo.removeTodos([1], "todos");
  answer("todo.deletion", restored);
  await undo.undo("todos");
  expect(calls).not.toContain("todo.restore");
  expect(undo.redoLabel("todos")).not.toBe("Redo");
  const sent = calls.length;
  await undo.undo("todos");
  expect(calls.length).toBe(sent);
});

it("u5170b_a_retry_of_the_same_unconfirmed_work_passes_the_gate", async () => {
  const { undo, calls, answer } = harness();
  answer("rail.remove", () => { throw new Error("link lost"); });
  await undo.removeRail("a", "First", "rail");
  expect(undo.uncertain()).toBe(true);
  const sent = calls.length;

  expect(await undo.removeRail("b", "Second", "rail")).toBe(false);
  expect(calls.length).toBe(sent);
  expect(undo.feedbackFailure()).toContain("First");

  answer("rail.remove", () => ({ deletion: { operation: "o", project: "p", restored: false } }));
  expect(await undo.removeRail("a", "First", "rail")).toBe(true);
  expect(undo.uncertain()).toBe(false);
});

it("u5991b_undo_started_during_a_remove_runs_after_it", async () => {
  const { undo, calls, answer } = harness();
  await undo.removeRail("done", "Done", "rail");
  answer("rail.restore", () => ({ deletion: { operation: "o", project: "p", restored: true } }));
  let release: () => void = () => undefined;
  answer("rail.remove", () => new Promise(resolve => { release = () => resolve({ deletion: { operation: "o2", project: "p", restored: false } }); }));
  const removing = undo.removeRail("next", "Next", "rail");
  const undoing = undo.undo("rail");
  await Promise.resolve();
  expect(calls).not.toContain("rail.restore");
  release();
  await Promise.all([removing, undoing]);
  expect(calls.indexOf("rail.restore")).toBeGreaterThan(calls.lastIndexOf("rail.remove"));

  const before = calls.length;
  void undo.undo("rail");
  expect(calls.length).toBeGreaterThan(before);
});

it("u5170a_the_rail_row_lifts_even_when_the_combinator_throws", async () => {
  const { undo, answer } = harness();
  const lifted: boolean[] = [];
  undo.bindRail(() => async kept => { lifted.push(kept); });
  await undo.removeRail("a", "First", "rail");
  answer("rail.restore", () => { throw new Error("link lost"); });
  await undo.undo("rail");
  expect(lifted).toEqual([false]);
  expect(undo.feedbackFailure()).toContain("link lost");
});
