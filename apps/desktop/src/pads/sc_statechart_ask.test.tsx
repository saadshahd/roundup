import { cleanup, fireEvent, render, waitFor } from "@solidjs/testing-library";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { createActor, createMachine } from "xstate";
import { input, mountAskBar } from "../ask/askFixture";
import { message } from "../testing/centreFixture";
import { ConnectedProjectContext } from "../state/connectedProject";
import { ToastHost } from "../testing/toastHost";
import { copy } from "./copy";
import PadRichEditor from "./PadRichEditor";
import type { Statechart, StatechartApi } from "./statechartBlock";
import { bundledRenderers, statechartMount, useRenderers } from "./visualKinds";

Range.prototype.getClientRects ??= () => document.body.getClientRects();

Range.prototype.getBoundingClientRect ??= () => new DOMRect();

// SAFETY: the stand-in answers the calls the block makes of the panner, which the library types as a wider instance.
const panner = (() => ({ setViewport: async () => true, scaleBy: async () => true, update: () => {}, destroy: () => {} })) as never;

// SAFETY: the block reads only x, y and zoom from the viewport.
const viewport = (() => ({ x: 0, y: 0, zoom: 1 })) as never;

// SAFETY: "free" is a member of the panner's scroll modes.
const scrollMode = "free" as never;

const api: StatechartApi = {
  createMachine: (config) => {
    // SAFETY: the config is a plain states map with string targets, which `createMachine` accepts.
    const machine = createMachine(config as never);

    return () => createActor(machine);
  },
  layout: async (boxes, moves) => ({
    width: 100,
    height: 100,
    boxes: Object.fromEntries(boxes.map(([id], at) => [id, { x: at * 10, y: 0 }])),
    routes: Object.fromEntries(moves.map(([key]) => [key, []])),
    labels: Object.fromEntries(moves.map(([key]) => [key, { x: 0, y: 0 }])),
  }),
  XYPanZoom: panner,
  getViewportForBounds: viewport,
  panOnScrollMode: scrollMode,
};

beforeEach(() => {
  useRenderers({ ...bundledRenderers, statechart: async () => api });
});

afterEach(() => {
  cleanup();
  useRenderers(bundledRenderers);
});

const chart = (writtenBy: string): Statechart => ({
  summary: "A Pad saves.",
  writtenBy,
  rules: [{ id: "r1", name: "Saved hides nothing", verdict: "broken" }],
  states: [
    { id: "a", label: "Saved", values: {}, breaks: [] },
    { id: "b", label: "Unsaved", values: {}, breaks: [] },
    { id: "d", label: "Hidden edit", values: {}, breaks: ["r1"] },
  ],
  start: "a",
  steps: [
    { from: "a", to: "b", label: "you type" },
    { from: "b", to: "d", label: "far edit" },
  ],
  stopped: "stopped",
});

const mountPad = async (writtenBy: string) => {
  const mounted = await mountAskBar();

  mounted.app.handlers["message.send"] = (params) => message(1, { to: params.to, body: params.body });
  const source = `before\n\n\`\`\`statechart\n${JSON.stringify(chart(writtenBy))}\n\`\`\`\n`;

  render(() => <ToastHost><ConnectedProjectContext value={mounted.connected}>
    <PadRichEditor item="pad" label="Body" source={{ name: "Plan", home: null }} text={source} readonly={false} autofocus={false} onChange={() => {}} onText={() => {}} onBlur={() => {}} onReady={() => {}} />
  </ConnectedProjectContext></ToastHost>);
  await waitFor(() => expect(document.querySelector(".statechart-state")).not.toBeNull());

  return mounted;
};

const state = (id: string) => document.querySelector<HTMLElement>(`.statechart-state[data-state=${id}]`) ?? document.body;

const askWhy = () => [...document.querySelectorAll<HTMLButtonElement>(".statechart-bar button")].find((node) => node.textContent === copy.statechartAskWhy) ?? document.body;

const sent = (app: { calls: { method: string; params: unknown }[] }) => app.calls.filter((call) => call.method === "message.send").map((call) => call.params);

const line = () => document.querySelector(".block-delivery")?.textContent ?? "";

it("sc12_ask_why_sends_one_note_for_a_breaking_state_and_leaves_the_ask_bar_closed", async () => {
  const { app } = await mountPad("docs");

  fireEvent.click(state("d"));
  fireEvent.click(askWhy());

  await waitFor(() => expect(line()).not.toBe(""));
  expect(sent(app)).toEqual([{ to: "docs", kind: "note", body: 'why does "Hidden edit" break "Saved hides nothing"? Path: Saved → (you type) Unsaved → (far edit) Hidden edit in “Plan”', replyTo: null }]);
  expect(input()).toBeNull();
});

it("sc12_ask_why_for_a_state_that_breaks_nothing_asks_how_it_can_be_reached", async () => {
  const { app } = await mountPad("docs");

  fireEvent.click(state("b"));
  fireEvent.click(askWhy());

  await waitFor(() => expect(sent(app)).toEqual([expect.objectContaining({ body: 'why can it reach "Unsaved"? Path: Saved → (you type) Unsaved in “Plan”' })]));
});

it("sc12_a_block_whose_writer_is_no_single_workstream_sends_nothing_and_says_so", async () => {
  const { app } = await mountPad("nobody");

  fireEvent.click(state("b"));
  fireEvent.click(askWhy());

  await waitFor(() => expect(line()).not.toBe(""));
  expect(sent(app)).toEqual([]);
});

it("sc13_the_changes_readback_offers_ask_why_only_with_an_ask_bar", () => {
  const draw = (_: string, label: string, run: () => void) => {
    const node = document.createElement("button");

    node.textContent = label;
    // listener-owner: the button is dropped with the test's host.
    node.addEventListener("click", run);

    return node;
  };

  const filled = vi.fn();
  const text = JSON.stringify(chart("docs"));
  const [withBar, without] = [document.createElement("div"), document.createElement("div")];

  document.body.append(withBar, without);

  const releases = [statechartMount(draw, filled)(withBar, { text, readonly: true, replace: () => {} }), statechartMount(draw)(without, { text, readonly: true, replace: () => {} })];

  return waitFor(() => expect(without.querySelector(".statechart-state")).not.toBeNull()).then(() => {
    fireEvent.click(withBar.querySelector(".statechart-state[data-state=b]") ?? withBar);
    fireEvent.click(without.querySelector(".statechart-state[data-state=b]") ?? without);

    const why = (host: HTMLElement) => [...host.querySelectorAll("button")].find((node) => node.textContent === copy.statechartAskWhy);

    expect(why(without)).toBeUndefined();
    expect(without.querySelector(".statechart-step")?.textContent).not.toBe("");
    fireEvent.click(why(withBar) ?? withBar);

    expect(filled).toHaveBeenCalledWith("docs", 'why can it reach "Unsaved"? Path: Saved → (you type) Unsaved', expect.any(Function));

    for (const release of releases) release();
  });
});
