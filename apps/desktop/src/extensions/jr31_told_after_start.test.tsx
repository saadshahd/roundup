import { cleanup, screen, waitFor, within } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import type { RailNode } from "@contracts/agent/RailNode";
import type { ExtensionState } from "@contracts/agent/ExtensionState";
import { mountCentre } from "../testing/centreFixture";
import type { FakeApp } from "../testing/fakeApp";
import { USER } from "../testing/nodes";

afterEach(cleanup);

const node = (state: ExtensionState, panel: boolean, supervision: string | null = null): RailNode => ({ id: "ext:/jira", name: "jira", parent: null, order: 0, kind: "extension", state, supervision, health: null, panel });

const told = { name: "jira.selected", args: [{ key: "selected", value: "true" }] };

const mount = async (first: RailNode, prepare?: (app: FakeApp) => void) => {
  const running = (now: RailNode) => now.kind === "extension" && now.state === "running";
  let now = first;

  const { app, connected } = await mountCentre([first], { select: first.id, prepare: fake => {
    fake.handlers["action.list"] = () => running(now) ? [{ name: "jira.selected", label: "jira.selected", keys: "", args: [{ key: "selected", type: "boolean", required: true }], available: true }] : [];
    fake.handlers["action.run"] = () => ({ status: "done" });
    fake.handlers["panel.read"] = () => ({ dir: "/jira" });
    prepare?.(fake);
  } });

  app.handlers["rail.tree"] = () => [now];

  const turn = async (next: RailNode) => {
    now = next;
    app.emit({ seq: 1, actor: USER, name: "rail.changed" });
    await connected.rail.settled();
    await new Promise(resolve => setTimeout(resolve, 0));
  };

  return { turn, runs: () => app.calls.filter(call => call.method === "action.run").map(call => call.params) };
};

it("jr31_a_mode_open_before_its_extension_runs_is_told_once_it_runs", async () => {
  const { turn, runs } = await mount(node("starting", false));

  expect(runs()).toEqual([]);
  await turn(node("running", false));

  await waitFor(() => expect(runs()).toEqual([told]));
});

it("jr31_an_extension_that_restarts_under_an_open_mode_is_told_again", async () => {
  const { turn, runs } = await mount(node("running", true));

  await waitFor(() => expect(runs()).toEqual([told]));
  await turn(node("restarting", false));
  await turn(node("running", false));

  await waitFor(() => expect(runs()).toEqual([told, told]));
  await turn(node("running", true));
  expect(runs()).toEqual([told, told]);
});

it("jr31_a_restart_the_rail_shows_only_as_a_lost_panel_is_told_again", async () => {
  const { turn, runs } = await mount(node("running", true));

  await waitFor(() => expect(runs()).toEqual([told]));
  await turn(node("running", false));

  await waitFor(() => expect(runs()).toEqual([told, told]));
});

it.each([
  ["starting", "Starting"],
  ["restarting", "Restarting in 1 s, was killed (signal 9)"],
  ["refused", "Refused: dist/index.js: register did not finish within 10 s and was stopped"],
] as const)("jr31_an_open_mode_that_is_%s_says_so", async (state, line) => {
  await mount(node(state, false, line));

  expect(await screen.findByText(line)).toBeDefined();
});

it("jr31_a_selection_that_failed_stays_named_in_the_panel", async () => {
  await mount(node("running", false), fake => { fake.handlers["action.run"] = () => { throw new Error("did not answer in time"); }; });

  const panel = await screen.findByLabelText("Jira panel");

  expect(await within(panel).findByText(/did not answer in time/)).toBeDefined();
});
