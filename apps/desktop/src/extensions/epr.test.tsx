import { cleanup, fireEvent, screen, waitFor, within } from "@solidjs/testing-library";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { afterEach, expect, it } from "vitest";
import type { Panel } from "@contracts/extension/Panel";
import type { RailNode } from "@contracts/agent/RailNode";
import type { ExtensionState } from "@contracts/agent/ExtensionState";
import { mountCentre } from "../testing/centreFixture";
import { USER } from "../testing/nodes";

afterEach(cleanup);

const kept: Panel[] = JSON.parse(readFileSync(resolve(process.cwd(), "../../extensions/hum/test/panels.json"), "utf8"));

const node = (state: ExtensionState, panel: boolean, supervision: string | null = null, health: string | null = null): RailNode => ({ id: "ext:/hum", name: "hum", parent: null, order: 0, kind: "extension", state, supervision, health, panel });

const selectedTold = { name: "hum.selected", args: [{ key: "selected", value: "true" }] };

const unselectedTold = { name: "hum.selected", args: [{ key: "selected", value: "false" }] };

const mount = async (first: RailNode) => {
  let now = first;
  const panel = kept[1];

  if (!panel) throw new Error("no kept panel");

  const { app, connected } = await mountCentre([first], { select: first.id, prepare: fake => {
    fake.handlers["action.list"] = () => [{ name: "hum.selected", label: "hum.selected", keys: "", args: [{ key: "selected", type: "boolean", required: true }], available: true }];
    fake.handlers["action.run"] = () => ({ status: "done" });
    fake.handlers["panel.read"] = () => now.kind === "extension" && now.panel ? { dir: "/hum", render: "r1", panel } : { dir: "/hum" };
    fake.handlers["panel.click"] = () => null;
  } });

  app.handlers["rail.tree"] = () => [now];

  const turn = async (next: RailNode) => {
    now = next;
    app.emit({ seq: 1, actor: USER, name: "rail.changed" });
    await connected.rail.settled();
    await new Promise(resolve => setTimeout(resolve, 0));
  };

  return { app, turn, runs: () => app.calls.filter(call => call.method === "action.run").map(call => call.params), clicks: () => app.calls.filter(call => call.method === "panel.click") };
};

const section = async () => await screen.findByLabelText("Hum panel");

it("epr1_a_refused_extension_with_no_panel_shows_its_cause", async () => {
  await mount(node("refused", false, "Refused: register did not finish"));

  await screen.findByText("Hum did not start");
  screen.getByText("Refused: register did not finish");
});

it("epr1_a_refused_extension_with_no_supervision_shows_no_line", async () => {
  await mount(node("refused", false));

  await screen.findByText("Hum did not start");
  expect(document.body.textContent?.includes("refused")).toBe(false);
});

it("epr1_a_restarting_extension_with_no_panel_shows_its_cause", async () => {
  await mount(node("restarting", false, "Restarting in 1 s"));

  await screen.findByText("Hum is restarting");
  screen.getByText("Restarting in 1 s");
  expect(within(await section()).queryByRole("button")).toBeNull();
});

it("epr2_a_refused_extension_keeps_its_panel_down_and_sends_no_click", async () => {
  const { clicks } = await mount(node("refused", true, "Refused: boom", "old note"));
  fireEvent.click(await screen.findByRole("button", { name: /dropped/ }));
  const row = (await screen.findByText("Todo 15")).closest<HTMLElement>(".panel-wait");

  if (!row) throw new Error("no row");

  expect((await section()).hasAttribute("data-down")).toBe(true);
  fireEvent.click(row);
  expect(clicks()).toHaveLength(0);
});

it("epr2_supervision_replaces_the_health_note", async () => {
  await mount(node("refused", true, "Refused: boom", "old note"));
  await screen.findByText("Todo 15");

  const panel = await section();

  expect(within(panel).getByText("Refused: boom").className.includes("panel-health")).toBe(true);
  expect(panel.textContent?.includes("old note")).toBe(false);
});

it("epr2_a_restarting_extension_with_a_panel_is_not_dimmed", async () => {
  await mount(node("restarting", true, "Restarting in 1 s"));
  await screen.findByText("Todo 15");

  expect((await section()).hasAttribute("data-down")).toBe(false);
});

it("epr3_a_new_cause_replaces_the_line", async () => {
  const { turn } = await mount(node("refused", false, "first cause"));

  await screen.findByText("first cause");
  await turn(node("refused", false, "second cause"));

  await screen.findByText("second cause");
  expect(document.body.textContent?.includes("first cause")).toBe(false);
});

it("epr3_the_last_cause_stays_through_starting", async () => {
  const { turn } = await mount(node("refused", false, "first cause"));

  await screen.findByText("first cause");
  await turn(node("starting", false));

  screen.getByText("Hum did not start");
  screen.getByText("first cause");
});

it("epr3_running_clears_the_cause", async () => {
  const { turn } = await mount(node("refused", false, "first cause"));

  await screen.findByText("first cause");
  await turn(node("running", false));

  await waitFor(() => expect(document.body.textContent?.includes("first cause")).toBe(false));
  expect(document.body.textContent?.includes("Hum did not start")).toBe(false);
});

it("epr3_a_refused_extension_is_told_selected_false", async () => {
  const { turn, runs } = await mount(node("running", true));

  await waitFor(() => expect(runs()).toEqual([selectedTold]));
  await turn(node("refused", true, "boom"));

  await waitFor(() => expect(runs()).toEqual([selectedTold, unselectedTold]));
  await turn(node("running", true));

  await waitFor(() => expect(runs()).toEqual([selectedTold, unselectedTold, selectedTold]));
});

it("epr4_a_refused_node_with_a_held_panel_is_dimmed_and_told_selected_false", async () => {
  const { runs, clicks } = await mount(node("refused", true, "Refused: boom"));
  const row = (await screen.findByText("Todo 15")).closest<HTMLElement>(".panel-wait");

  if (!row) throw new Error("no row");

  expect((await section()).hasAttribute("data-down")).toBe(true);
  fireEvent.click(row);
  expect(clicks()).toHaveLength(0);
  expect(runs()).toEqual([]);
});

it("epr4_running_undims_the_panel_and_tells_selected_true", async () => {
  const { turn, runs } = await mount(node("refused", true, "Refused: boom"));

  await screen.findByText("Todo 15");
  await turn(node("running", true));

  await waitFor(() => expect((screen.getByLabelText("Hum panel")).hasAttribute("data-down")).toBe(false));
  await waitFor(() => expect(runs()).toEqual([selectedTold]));
});
