import { cleanup, screen, waitFor, within } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import type { ActionRow } from "@contracts/action/ActionRow";
import type { RailNode } from "@contracts/agent/RailNode";
import { mountCentre } from "../testing/centreFixture";

afterEach(cleanup);

const node = (name: string): RailNode => ({ id: `ext:/${name}`, name, parent: null, order: 0, kind: "extension", state: "running", health: null, panel: true });

const row = (name: string): ActionRow => ({ name, label: name, keys: "", args: [{ key: "selected", type: "boolean", required: true }], available: true });

const runs = (app: { calls: readonly { method: string; params?: unknown }[] }) => app.calls.filter(call => call.method === "action.run").map(call => call.params);

const mount = (declared: string[]) => mountCentre([node("jira"), node("hum")], { select: null, prepare: app => { app.handlers["action.list"] = () => declared.map(row); app.handlers["action.run"] = () => ({ status: "done" }); app.handlers["panel.read"] = () => ({ dir: "/jira" }); } });

it("jr27_selecting_the_mode_runs_selected_true", async () => {
  const { app, connected } = await mount(["jira.selected"]);

  connected.rail.select("ext:/jira");

  await waitFor(() => expect(runs(app)).toEqual([{ name: "jira.selected", args: [{ key: "selected", value: "true" }] }]));
});

it("jr27_leaving_the_mode_runs_selected_false", async () => {
  const { app, connected } = await mount(["jira.selected"]);

  connected.rail.select("ext:/jira");
  await waitFor(() => expect(runs(app)).toHaveLength(1));
  connected.rail.select("ext:/hum");

  await waitFor(() => expect(runs(app)).toEqual([{ name: "jira.selected", args: [{ key: "selected", value: "true" }] }, { name: "jira.selected", args: [{ key: "selected", value: "false" }] }]));
});

it("jr27_no_selected_action_no_call", async () => {
  const { app, connected } = await mount([]);

  connected.rail.select("ext:/jira");
  await waitFor(() => expect(app.calls.some(call => call.method === "action.list")).toBe(true));

  expect(runs(app)).toEqual([]);
});

it("jr27_selection_failure_is_announced_inside_the_panel", async () => {
  const { app, connected } = await mount(["jira.selected"]);

  app.handlers["action.run"] = () => { throw new Error("boom"); };

  connected.rail.select("ext:/jira");

  const panel = await screen.findByLabelText("jira panel");

  expect(await within(panel).findByRole("alert")).toBeTruthy();
});
