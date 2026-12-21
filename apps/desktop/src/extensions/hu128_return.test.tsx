import { cleanup, fireEvent, screen, waitFor } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import type { RailNode } from "@contracts/agent/RailNode";
import type { CurrentPanel } from "@contracts/extension/CurrentPanel";
import { mountCentre } from "../testing/centreFixture";
import type { Element } from "@contracts/extension/Element";
import { agent } from "../testing/nodes";

afterEach(cleanup);

const extension: RailNode = { id: "ext:/hum", name: "hum", parent: null, order: 0, kind: "extension", state: "running", health: null, panel: true };

const track: Element = { kind: "step-track", steps: ["Talk", "Plan", "Build", "Check", "Review", "Land"], at: 2, passed: [0, 1], label: "Agent", tone: "accent", actions: [null, null, { name: "open", args: {}, open: { agent: "a1" } }, null, null, null] };

const shown: CurrentPanel = {
  dir: "/hum", render: "r1",
  panel: { root: "root", elements: {
    root: { kind: "stack", children: ["wait-1", "wait-2"] },
    "wait-1": { kind: "wait-row", icon: "clock", title: "#1 First", tone: "neutral", track: "t1", children: ["t1"] },
    t1: track,
    "wait-2": { kind: "wait-row", icon: "clock", title: "#2 Second", tone: "neutral", track: "t2", children: ["t2"] },
    t2: track,
  } },
};

const mount = () => mountCentre([extension, agent("a1", "idle", "", { parent: null })], { select: extension.id, prepare: app => {
  app.handlers["panel.read"] = () => shown;
  app.handlers["panel.click"] = () => null;
} });

it("hu128_the_hum_row_returns_with_the_chosen_todo", async () => {
  const { connected } = await mount();

  await waitFor(() => expect(screen.getAllByRole("option")).toHaveLength(2));
  fireEvent.click(screen.getAllByRole("option")[1] ?? document.body);
  await waitFor(() => expect(screen.getAllByRole("option")[1]?.getAttribute("aria-selected")).toBe("true"));

  fireEvent.click((await screen.findAllByRole("button", { name: "Build" })).at(-1) ?? document.body);
  expect(connected.rail.selected()).toBe("a1");

  connected.rail.select(extension.id);

  await waitFor(() => expect(screen.getAllByRole("option")[1]?.getAttribute("aria-selected")).toBe("true"));
});

it("hu128_the_terminal_icon_opens_the_real_terminal", async () => {
  const { app, connected } = await mount();

  fireEvent.click((await screen.findAllByRole("button", { name: "Build" }))[0] ?? document.body);

  expect(connected.rail.selected()).toBe("a1");
  expect(app.calls.some(call => call.method === "panel.click")).toBe(false);
});
