import { cleanup, fireEvent, screen } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import type { RailNode } from "@contracts/agent/RailNode";
import type { CurrentPanel } from "@contracts/extension/CurrentPanel";
import { mountCentre } from "../testing/centreFixture";
import { agent } from "../testing/nodes";

afterEach(cleanup);

const extension: RailNode = { id: "ext:/hum", name: "hum", parent: null, order: 0, kind: "extension", state: "running", health: null, panel: true };

const shown: CurrentPanel = {
  dir: "/hum", render: "r1",
  panel: { root: "root", elements: {
    root: { kind: "stack", children: ["row"] },
    row: { kind: "row", title: "#106 Serve recorded browser assets", children: ["track"] },
    track: { kind: "step-track", steps: ["shaping", "building", "checking"], at: 1, passed: [0], label: "steps", actions: [
      { name: "open", args: {}, open: { agent: "a1" } }, { name: "open", args: {}, open: { agent: "a2" } }, null,
    ] },
  } },
};

it("hu105_a_state_action_opens_the_agent_view", async () => {
  const { app, connected } = await mountCentre([extension, agent("a1", "idle", "", { parent: null }), agent("a2", "idle", "", { parent: null })], { select: extension.id, prepare: app => { app.handlers["panel.read"] = () => shown; } });

  fireEvent.click(await screen.findByRole("button", { name: "shaping" }));
  expect(connected.rail.selected()).toBe("a1");
  expect(app.calls.some(call => call.method === "panel.click")).toBe(false);
});

it("hu88_the_renderer_draws_the_chip_text", async () => {

  const chip = { kind: "chip", text: "landed", tone: "neutral" } as const;

  const chipped: CurrentPanel = { dir: "/hum", render: "r1", panel: { root: "root", elements: {
    root: { kind: "stack", children: ["row"] },
    row: { kind: "row", title: "#270 Fix the docs", chip: "row-270-chip", children: [] },
    "row-270-chip": chip,
  } } };


  await mountCentre([extension], { select: extension.id, prepare: app => { app.handlers["panel.read"] = () => chipped; } });


  await screen.findByText("#270 Fix the docs");
  expect(document.querySelector(".panel-chip")?.textContent).toBe(chip.text);
});

it("hu159_a_tracked_row_says_who_holds_it", async () => {
  const said: CurrentPanel = { dir: "/hum", render: "r1", panel: { root: "root", elements: {
    root: { kind: "stack", children: ["wait"] },
    wait: { kind: "wait-row", icon: "clock", title: "#7 Stuck", children: [], track: "track", mark: "failed", holder: "You", sentence: "Checks failed." },
    track: { kind: "step-track", steps: ["shaping"], at: 0, passed: [], label: "steps" },
  } } };

  await mountCentre([extension], { select: extension.id, prepare: app => { app.handlers["panel.read"] = () => said; } });

  await screen.findByText("Checks failed.");
  expect(document.querySelector(".panel-wait[data-tracked] .panel-path-mark[data-mark='failed']")).not.toBeNull();
});
