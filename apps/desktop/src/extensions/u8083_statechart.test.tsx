import { cleanup, fireEvent, screen, waitFor } from "@solidjs/testing-library";
import { afterEach, expect, it, vi } from "vitest";
import type { RailNode } from "@contracts/agent/RailNode";
import type { CurrentPanel } from "@contracts/extension/CurrentPanel";
import { loadLayout } from "../ui/graphLayout";
import { mountCentre } from "../testing/centreFixture";
import { agent } from "../testing/nodes";

afterEach(cleanup);

const extension: RailNode = { id: "ext:/hum", name: "hum", parent: null, order: 0, kind: "extension", state: "running", health: null, panel: true };

const panelOf = (tone: "accent" | "amber" | "red"): CurrentPanel => ({
  dir: "/hum", render: "r1",
  panel: { root: "root", elements: {
    root: { kind: "stack", children: ["row"] },
    row: { kind: "row", title: "#106 Serve recorded browser assets", children: ["chart"] },
    chart: { kind: "statechart", current: "checking", tone,
      states: [{ id: "queued", label: "queued", visits: 1 }, { id: "building", label: "building", visits: 1, open: { agent: "a1" } }, { id: "checking", label: "checking", visits: 2 }, { id: "done", label: "done", visits: 0 }],
      arrows: [{ from: "queued", to: "building", taken: true }, { from: "building", to: "checking", taken: true }, { from: "checking", to: "done", taken: false }] },
  } },
});

const shown = panelOf("accent");

const boxes: [string, { width: number; height: number }][] = [["a", { width: 60, height: 24 }], ["b", { width: 60, height: 24 }], ["c", { width: 60, height: 24 }]];

const moves: [string, string, string][] = [["a>b", "a", "b"], ["b>c", "b", "c"], ["a>c", "a", "c"]];

it("u8083_the_chart_lays_out_through_the_one_loader", async () => {
  const layout = await loadLayout();
  const laid = await layout(boxes, moves, "DOWN", { elk: { "elk.edgeRouting": "ORTHOGONAL" } });
  const route = laid.routes["a>b"] ?? [];

  expect(laid.boxes.b?.y).toBeGreaterThan(laid.boxes.a?.y ?? 0);
  expect(route.length).toBeGreaterThanOrEqual(2);
  expect(route.every((point, index) => index === 0 || point.x === route[index - 1]?.x || point.y === route[index - 1]?.y)).toBe(true);
});

it("u8083_the_pad_statechart_still_lays_out_as_before", async () => {
  const layout = await loadLayout();
  const laid = await layout(boxes, [["a>b", "a", "b", { width: 24, height: 20 }]], "DOWN");

  expect(laid.labels["a>b"]).toBeDefined();
  expect(((laid.routes["a>b"] ?? []).length - 1) % 3).toBe(0);
});

it("u8083_elkjs_loads_on_the_first_chart", async () => {
  const made = vi.fn();
  // SAFETY: the loader needs only a default export that constructs and lays out; the fake counts the construction.
  const load = vi.fn(async () => ({ default: class { constructor() { made(); } layout = async () => ({ children: [], edges: [] }); } as never }));

  expect(load).not.toHaveBeenCalled();
  await loadLayout(load);
  expect(load).toHaveBeenCalledTimes(1);
  expect(made).toHaveBeenCalledTimes(1);
});

const mountChart = (panel: CurrentPanel = shown) => mountCentre([extension, agent("a1", "idle", "", { parent: null })], { select: extension.id, prepare: app => { app.handlers["panel.read"] = () => panel; } });

it("u8083_states_draw_passed_current_and_unreached", async () => {
  await mountChart();
  await screen.findByRole("button", { name: "building" });

  const states = [...document.querySelectorAll(".panel-chart-box")].map(box => box.getAttribute("data-state"));

  expect(states.toSorted()).toEqual(["later", "now", "past", "past"]);
  expect(document.querySelectorAll(".panel-chart-tick")).toHaveLength(2);
});

it("u8083_a_repeated_state_draws_its_count", async () => {
  await mountChart();
  await screen.findByRole("button", { name: "building" });

  expect([...document.querySelectorAll(".panel-chart-visits")].map(each => each.textContent)).toEqual(["×2"]);
});

it("u8083_the_tone_picks_the_current_wash", async () => {
  await mountChart(panelOf("red"));
  await screen.findByRole("button", { name: "building" });

  await waitFor(() => expect(document.querySelector('.panel-chart-box[data-state="now"]')?.getAttribute("data-tone")).toBe("red"));
  expect(document.querySelectorAll(".panel-chart-box[data-tone]")).toHaveLength(1);
});

it("u8083_taken_arrows_draw_apart_from_the_rest", async () => {
  await mountChart();
  await screen.findByRole("button", { name: "building" });

  expect(document.querySelectorAll(".panel-chart-arrow")).toHaveLength(3);
  expect(document.querySelectorAll(".panel-chart-arrow[data-taken]")).toHaveLength(2);
});

it("u8083_a_state_with_an_agent_opens_it", async () => {
  const { app, connected } = await mountChart();

  fireEvent.click(await screen.findByRole("button", { name: "building" }));
  expect(connected.rail.selected()).toBe("a1");

  connected.rail.select(extension.id);
  const state = await screen.findByRole("button", { name: "building" });

  state.focus();
  fireEvent.keyDown(state, { key: "Enter" });
  expect(connected.rail.selected()).toBe("a1");
  expect(app.calls.some(call => call.method === "panel.click")).toBe(false);
});

it("u8083_a_state_without_one_takes_no_click", async () => {
  await mountChart();
  await screen.findByRole("button", { name: "building" });

  expect(document.querySelectorAll(".panel-chart-open")).toHaveLength(1);
});
