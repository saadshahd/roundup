import { cleanup, fireEvent, waitFor, within } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import type { Kind } from "@contracts/Kind";
import { agent, event, workstream } from "../testing/nodes";
import { mountRail, rowOf, settled } from "./railFixture";
import { copy } from "./copy";

afterEach(cleanup);

const tree = () => [
  workstream("chosen", { order: 0 }), agent("chosen-child", "working", "x", { parent: "chosen" }),
  workstream("needs", { order: 1 }), agent("needs-child", "needs-you", "x", { parent: "needs" }),
  workstream("failed", { order: 2 }), agent("failed-child", "error", "x", { parent: "failed" }),
  workstream("busy", { order: 3 }), agent("busy-child", "working", "x", { parent: "busy" }),
  workstream("idle", { order: 4 }), agent("idle-child", "idle", "x", { parent: "idle" }),
];

const opens = (id: string) => rowOf(id).getAttribute("aria-expanded") === "true";

const shown = (id: string) => document.querySelector(`.rail-tree [data-id="${id}"]`) !== null;

const becomes = (app: { emit: (value: ReturnType<typeof event>) => void }, id: string, revision: number, kind: Kind) =>
  app.emit(event({ name: "agent.status", data: { id, attempt: "1", status_revision: String(revision), status: { kind, label: kind, since: revision, finished: "0" } } }));

const open = async () => {
  const mounted = await mountRail(tree(), [], undefined, undefined, { autofold: true });

  mounted.rail.select("chosen");
  await settled();

  return mounted;
};

it("rf1a_only_the_chosen_line_and_the_needing_or_failed_stay_open", async () => {
  await open();

  expect(["chosen", "needs", "failed", "busy", "idle"].map(opens)).toEqual([true, true, true, false, false]);
  expect(["chosen-child", "needs-child", "failed-child", "busy-child", "idle-child"].map(shown)).toEqual([true, true, true, false, false]);
});

it("rf1b_selection_and_state_changes_refold_the_rail", async () => {
  const { app, rail } = await open();

  rail.select("busy");
  await settled();
  expect(["chosen", "busy"].map(opens)).toEqual([false, true]);

  becomes(app, "needs-child", 2, "working");
  await waitFor(() => expect(opens("needs")).toBe(false));
  becomes(app, "idle-child", 2, "needs-you");
  await waitFor(() => expect(opens("idle")).toBe(true));
  expect(app.calls.filter(call => call.method.startsWith("rail.") && call.method !== "rail.tree")).toEqual([]);
});

it("rf1c_a_click_opens_one_row_until_its_state_changes", async () => {
  const { app } = await open();

  fireEvent.click(within(rowOf("busy")).getByRole("button", { name: /^(Expand|Show \d+ Agents?)$/ }));
  await waitFor(() => expect(opens("busy")).toBe(true));
  expect(opens("idle")).toBe(false);
  expect(shown("busy-child")).toBe(true);

  fireEvent.click(within(rowOf("busy")).getByRole("button", { name: copy.collapse }));
  await waitFor(() => expect(opens("busy")).toBe(false));

  fireEvent.click(within(rowOf("idle")).getByRole("button", { name: /^(Expand|Show \d+ Agents?)$/ }));
  await waitFor(() => expect(opens("idle")).toBe(true));
  becomes(app, "idle-child", 2, "needs-you");
  becomes(app, "idle-child", 3, "idle");
  await waitFor(() => expect(opens("idle")).toBe(false));
});
