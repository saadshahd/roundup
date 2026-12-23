import { cleanup, waitFor } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import type { RunResult } from "@contracts/action/RunResult";
import type { ActionRow } from "@contracts/action/ActionRow";
import type { RailNode } from "@contracts/agent/RailNode";
import { mountCentre } from "../testing/centreFixture";

afterEach(cleanup);

const node = (name: string): RailNode => ({ id: `ext:/${name}`, name, parent: null, order: 0, kind: "extension", state: "running", health: null, panel: true });

const row = (name: string): ActionRow => ({ name, label: name, keys: "", args: [{ key: "selected", type: "boolean", required: true }], available: true });

const mount = (run: () => Promise<RunResult> | RunResult) => mountCentre([node("jira"), node("hum")], { select: null, prepare: app => {
  app.handlers["action.list"] = () => ["jira.selected", "hum.selected"].map(row);
  app.handlers["action.run"] = run;
  app.handlers["panel.read"] = () => ({ dir: "/jira" });
} });

const lines = (app: { calls: readonly { method: string; params?: unknown }[] }) => app.calls.filter(call => call.method === "action.run").map(call => JSON.stringify(call.params));

const want = (name: string, selected: boolean) => JSON.stringify({ name: `${name}.selected`, args: [{ key: "selected", value: String(selected) }] });

const tick = () => new Promise(resolve => setTimeout(resolve, 0));

const pick = async (connected: { rail: { select: (id: string) => void } }, ...ids: string[]) => {
  for (const id of ids) {
    connected.rail.select(id);
    await tick();
  }
};

const flip = (connected: { rail: { select: (id: string) => void } }) => pick(connected, "ext:/jira", "ext:/hum", "ext:/jira");

const done = (): RunResult => ({ status: "done" });

it("jr28_selected_calls_reach_the_daemon_in_selection_order", async () => {
  let inflight = 0;
  let overlapped = false;

  const { app, connected } = await mount(async () => {
    inflight += 1;
    overlapped ||= inflight > 1;
    await new Promise(resolve => setTimeout(resolve, 5));
    inflight -= 1;

    return done();
  });

  await flip(connected);

  await waitFor(() => expect(lines(app)).toHaveLength(5));

  expect(overlapped).toBe(false);
  expect(lines(app)).toEqual([want("jira", true), want("jira", false), want("hum", true), want("hum", false), want("jira", true)]);
});

it("jr28_a_to_b_to_a_leaves_a_selected_true", async () => {
  const { app, connected } = await mount(done);

  await flip(connected);

  await waitFor(() => expect(lines(app)).toHaveLength(5));

  expect(lines(app).filter(each => each.includes("jira")).at(-1)).toBe(want("jira", true));
});

it("jr28_a_failed_selected_does_not_hold_back_the_next", async () => {
  let count = 0;

  const { app, connected } = await mount(() => {
    count += 1;

    if (count === 1) throw new Error("boom");

    return done();
  });

  await pick(connected, "ext:/jira", "ext:/hum");

  await waitFor(() => expect(lines(app)).toEqual([want("jira", true), want("jira", false), want("hum", true)]));
});

it("jr28_one_change_sends_each_call_once", async () => {
  const { app, connected } = await mount(done);

  await pick(connected, "ext:/jira");
  await waitFor(() => expect(lines(app)).toHaveLength(1));
  await pick(connected, "ext:/hum");

  await waitFor(() => expect(lines(app)).toHaveLength(3));

  expect(lines(app)).toEqual([want("jira", true), want("jira", false), want("hum", true)]);
});
