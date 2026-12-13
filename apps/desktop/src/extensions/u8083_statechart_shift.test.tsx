import { cleanup, render, screen, waitFor } from "@solidjs/testing-library";
import { afterEach, expect, it, vi } from "vitest";
import type { Element } from "@contracts/extension/Element";
import type { Layout, LayoutGraph, Size } from "../ui/graphLayout";
import { drawStatechart } from "./Statechart";

type Chart = Extract<Element, { kind: "statechart" }>;

const waiting: (() => void)[] = [];

// The layout is not the subject here: each box sits in its own row, and each call waits until the test lets it finish.
const graph = vi.fn((boxes: [string, Size][]) => new Promise<Layout>(resolve => waiting.push(() => resolve({
  boxes: Object.fromEntries(boxes.map(([id], row) => [id, { x: 0, y: row * 36 }])),
  routes: {}, labels: {}, width: 120, height: boxes.length * 36,
}))));

const load = async (): Promise<LayoutGraph> => graph;

afterEach(cleanup);

const chartOf = (...labels: string[]): Chart => ({ kind: "statechart", states: labels.map(label => ({ id: label, label, visits: 0 })), arrows: [] });

/** Lets the layout the chart asked for finish. */
const finish = async () => {
  await vi.waitFor(() => expect(waiting.length).toBeGreaterThan(0));
  waiting.splice(0).forEach(done => done());
};

const drawn = (label: string) => screen.findByText(label, { selector: ".panel-chart-label" });

it("u8083_a_redraw_keeps_the_chart_until_the_new_layout", async () => {
  render(() => drawStatechart("/hum/redraw", chartOf("planning", "writing"), () => undefined, load));
  await finish();
  await drawn("writing");
  cleanup();

  render(() => drawStatechart("/hum/redraw", chartOf("planning", "writing", "checking"), () => undefined, load));

  expect(await drawn("writing")).toBeDefined();
  expect(document.querySelectorAll(".panel-chart-label")).toHaveLength(2);

  await finish();

  expect(await drawn("checking")).toBeDefined();
});

it("u8083_another_todo_never_shows_the_last_chart", async () => {
  render(() => drawStatechart("/hum/first", chartOf("reading", "noting"), () => undefined, load));
  await finish();
  await drawn("noting");
  cleanup();

  const { container } = render(() => drawStatechart("/hum/second", chartOf("sorting", "filing"), () => undefined, load));

  expect(container.querySelector(".panel-chart-drawing")).toBeNull();
  expect(container.querySelector<HTMLElement>(".panel-chart-pending")?.style.height).toBe("72px");

  await finish();

  expect(await drawn("filing")).toBeDefined();
});

it("dc9841i_a_chart_renders_without_a_layout_cache", async () => {
  render(() => drawStatechart("/hum/one", chartOf("drafting", "sending"), () => undefined, load));
  await finish();
  await drawn("sending");
  cleanup();

  const calls = graph.mock.calls.length;

  render(() => drawStatechart("/hum/two", chartOf("drafting", "sending"), () => undefined, load));
  await waitFor(() => expect(graph.mock.calls.length).toBe(calls + 1));
});
