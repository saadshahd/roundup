import type { RailNode } from "@contracts/agent/RailNode";
import { cleanup, fireEvent, screen, waitFor, within } from "@solidjs/testing-library";
import { flush } from "solid-js";
import { afterEach, expect, it, vi } from "vitest";
import { RpcError } from "../app/seam";
import { agent, mode, node } from "../testing/nodes";
import { copy } from "./copy";
import { mountRail, railCallsTo, rowOf } from "./railFixture";

afterEach(() => {
  vi.useRealTimers();
  cleanup();
});

const open = (name: string) => fireEvent.contextMenu(rowOf(name), { clientX: 1, clientY: 1 });

const labelsOf = (name: string, app: Awaited<ReturnType<typeof mountRail>>["app"]) => {
  open(name);

  return app.menuLabels();
};

const word = (name: string) => within(rowOf(name)).queryByRole("status")?.textContent ?? "";

const table = [
  { name: "an Agent with a conversation", nodes: [agent("a", "idle", "ready", { name: "alpha", has_conversation: true })], shown: true },
  { name: "a Workstream with a conversation", nodes: [node("a", { kind: "workstream", name: "alpha", has_conversation: true })], shown: true },
  { name: "an Agent with no conversation", nodes: [agent("a", "idle", "ready", { name: "alpha", has_conversation: false })], shown: false },
  { name: "a Mode", nodes: [mode("a", "do it", { name: "alpha", has_conversation: true })], shown: false },
];

it.each(table)("rgn1_the_item_shows_on_the_rows_of_the_table $name", async ({ nodes, shown }) => {
  const { app } = await mountRail(nodes);

  const labels = labelsOf("alpha", app);

  expect(labels.includes(copy.regenerateName)).toBe(shown);

  if (shown && labels.includes("Rename")) expect(labels.indexOf(copy.regenerateName)).toBe(labels.indexOf("Rename") + 1);
});

it("rgn1_naming_stays_until_the_call_answers", async () => {
  const { app } = await mountRail([agent("a", "idle", "ready", { name: "alpha", has_conversation: true })]);
  let answer: (value: RailNode) => void = () => {};

  app.handlers["rail.regenerateName"] = () => new Promise<RailNode>(resolve => { answer = resolve; });

  open("alpha");
  void app.pickMenu(copy.regenerateName);

  await waitFor(() => expect(within(rowOf("alpha")).getByRole("status").textContent).toBe(copy.naming));
  expect(labelsOf("alpha", app).includes(copy.regenerateName)).toBe(false);

  app.handlers["rail.tree"] = () => [agent("a", "idle", "ready", { name: "gamma", has_conversation: true })];
  answer(agent("a", "idle", "ready", { name: "gamma", has_conversation: true }));

  await waitFor(() => expect(screen.queryByText(copy.naming)).toBeNull());
  expect(railCallsTo(app, "rail.regenerateName")).toEqual([{ id: "a" }]);
});

it("rgn2_a_new_name_is_stored_and_shown", async () => {
  const { app } = await mountRail([agent("a", "idle", "ready", { name: "alpha", has_conversation: true })]);
  app.handlers["rail.regenerateName"] = () => {
    app.handlers["rail.tree"] = () => [agent("a", "idle", "ready", { name: "gamma", has_conversation: true })];

    return agent("a", "idle", "ready", { name: "gamma", has_conversation: true });
  };

  open("alpha");
  await app.pickMenu(copy.regenerateName);

  expect((await screen.findByText("gamma")).isConnected).toBe(true);
  expect(screen.queryByText(copy.naming)).toBeNull();
});

it("rgn2_the_same_name_says_so_for_1500_ms", async () => {
  const { app } = await mountRail([agent("a", "idle", "ready", { name: "alpha", has_conversation: true }), agent("b", "idle", "ready", { name: "beta", order: 1 })]);
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
  app.handlers["rail.regenerateName"] = () => agent("a", "idle", "ready", { name: "alpha", has_conversation: true });

  open("alpha");
  void app.pickMenu(copy.regenerateName);
  await vi.advanceTimersByTimeAsync(10);

  expect(word("alpha")).toBe(copy.sameName);
  vi.advanceTimersByTime(1480);
  flush();
  expect(word("alpha")).toBe(copy.sameName);
  vi.advanceTimersByTime(30);
  flush();
  expect(word("alpha")).toBe("");
  expect(app.calls.some(call => call.method === "rail.rename")).toBe(false);
});

it("rgn2_undo_and_redo_move_between_names", async () => {
  const { app, connected } = await mountRail([agent("a", "idle", "ready", { name: "alpha", has_conversation: true })]);
  app.handlers["rail.regenerateName"] = () => agent("a", "idle", "ready", { name: "gamma", has_conversation: true });
  app.handlers["rail.rename"] = () => agent("a", "idle", "ready", { name: "x", has_conversation: true });

  open("alpha");
  await app.pickMenu(copy.regenerateName);
  await waitFor(() => expect(word("alpha")).toBe(""));

  await connected.drafts.undo.undo("rail");
  await connected.drafts.undo.redo("rail");

  expect(railCallsTo(app, "rail.rename")).toEqual([{ id: "a", name: "alpha" }, { id: "a", name: "gamma" }]);
});

it("rgn3_a_failed_call_keeps_the_name_and_shows_the_line", async () => {
  const { app } = await mountRail([agent("a", "idle", "ready", { name: "alpha", has_conversation: true })]);
  app.handlers["rail.regenerateName"] = () => { throw new RpcError(-32602, "the model refused"); };

  open("alpha");
  await app.pickMenu(copy.regenerateName);

  await waitFor(() => expect(screen.getAllByText(/Regenerate name: /).length).toBeGreaterThan(0));
  expect(screen.queryByText(copy.naming)).toBeNull();
  expect(word("alpha")).toBe("");
});
