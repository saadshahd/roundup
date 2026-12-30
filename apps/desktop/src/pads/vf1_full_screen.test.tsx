import { cleanup, fireEvent, screen, waitFor } from "@solidjs/testing-library";
import { createElement } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { createActor, createMachine } from "xstate";
import { AGENT, openPad, openShelf, padOf } from "./padsFixture";
import { copy } from "./copy";
import type { CanvasApi } from "./drawingBlock";
import type { MermaidApi } from "./mermaidBlock";
import type { StatechartApi } from "./statechartBlock";
import { bundledRenderers, useRenderers } from "./visualKinds";

window.matchMedia ??= (query) => ({ matches: false, media: query, onchange: null, addListener: () => undefined, removeListener: () => undefined, addEventListener: () => undefined, removeEventListener: () => undefined, dispatchEvent: () => false });

const panner = { setViewport: vi.fn(async (_view: { x: number; y: number; zoom: number }, _options?: { duration: number }) => true), getViewport: vi.fn(() => ({ x: 7, y: 7, zoom: 2 })), scaleBy: vi.fn(async () => true), update: vi.fn(), destroy: vi.fn() };

const bounds = vi.fn((box: { x: number; y: number }, width?: number) => ({ x: box.x, y: box.y, zoom: (width ?? 1) / 100 }));

const statechart: StatechartApi = {
  createMachine: (config) => {
    // SAFETY: the config is a plain states map with string targets, which `createMachine` accepts.
    const machine = createMachine(config as never);

    return () => createActor(machine);
  },
  layout: async (boxes) => ({ width: 100, height: 100, boxes: Object.fromEntries(boxes.map(([id], at) => [id, { x: at * 10, y: 0 }])), routes: {}, labels: {} }),
  // SAFETY: the block calls `update`, `setViewport`, `getViewport`, `scaleBy` and `destroy`.
  XYPanZoom: (() => panner) as never,
  // SAFETY: the block reads only x, y and zoom from the viewport.
  getViewportForBounds: bounds as never,
  // SAFETY: "free" is a member of the panner's scroll modes.
  panOnScrollMode: "free" as never,
};

const mermaid: MermaidApi = { initialize: () => undefined, parse: async () => undefined, render: async () => ({ svg: "<svg><text>drawn</text></svg>" }) };

const canvas: CanvasApi = {
  convertToExcalidrawElements: (skeleton) => skeleton.map((element, index) => ({ id: String(element.id ?? `e${index}`), version: 1 })),
  exportToSvg: async () => "",
  fromMermaid: async () => [],
  restoreElements: (stored) => stored.map((element) => ({ id: String(element.id), version: element.version ?? 1 })),
  Excalidraw: () => createElement("div", { "data-testid": "canvas" }, "scene"),
};

const chart = JSON.stringify({ summary: "s", writtenBy: "a", rules: [], states: [{ id: "a", label: "Saved", values: {}, breaks: [] }], start: "a", steps: [], stopped: "" });

const kinds: { language: string; text: string; ready: string; surface: string; nonCanvas: readonly string[] }[] = [
  { language: "mermaid", text: "graph TD\nA-->B", ready: ".visual-mermaid svg", surface: "", nonCanvas: [] },
  {
    language: "excalidraw",
    text: '{"type":"excalidraw","version":2,"elements":[{"type":"rectangle","id":"a","x":0,"y":0,"width":16,"height":8}]}',
    ready: "[data-testid=canvas]",
    surface: ".visual-drawing-surface",
    nonCanvas: [".visual-full-control", ".visual-drawing-frame", ".visual-drawing-edit"],
  },
  {
    language: "statechart",
    text: chart,
    ready: ".statechart-state",
    surface: ".statechart-pane",
    nonCanvas: [".visual-full-control", ".statechart-chart", ".statechart-summary", ".statechart-zoom button"],
  },
];

beforeEach(() => {
  useRenderers({ ...bundledRenderers, mermaid: async () => mermaid, canvas: async () => canvas, statechart: async () => statechart });
});

afterEach(() => {
  cleanup();
  useRenderers(bundledRenderers);
  vi.clearAllMocks();
});

const must = <Item,>(item: Item | null | undefined): Item => {
  if (item === null || item === undefined) throw new Error("expected the element to exist");

  return item;
};

const open = async (kind: (typeof kinds)[number]) => {
  const { app } = await openShelf([padOf("note", AGENT, `intro\n\n\`\`\`${kind.language}\n${kind.text}\n\`\`\`\n`)]);

  await openPad("note");
  await waitFor(() => expect(document.querySelector(kind.ready)).not.toBeNull());

  return { app, control: screen.getByRole("button", { name: copy.fullScreen }), layer: () => document.querySelector(".visual-full") };
};

describe.each(kinds)("vf1 full screen: $language", (kind) => {
  it("vf1_the_control_opens_each_kind_in_a_full_window_layer", async () => {
    const { control, layer } = await open(kind);

    expect(control.getAttribute("aria-pressed")).toBe("false");
    expect(layer()).toBeNull();
    fireEvent.click(control);
    await waitFor(() => expect(layer()?.querySelector(kind.ready)).not.toBeNull());
    expect(control.getAttribute("aria-pressed")).toBe("true");
  });

  it("vf1_esc_the_button_and_an_outside_click_close_it_and_return_focus_to_the_control", async () => {
    const { control, layer } = await open(kind);

    for (const close of [() => fireEvent.keyDown(must(layer()), { key: "Escape" }), () => fireEvent.click(must(must(layer()).querySelector("button"))), () => { const backdrop = must(document.querySelector(".app-dialog-backdrop"));

 for (const type of ["pointerdown", "mousedown", "pointerup", "mouseup", "click"]) fireEvent(backdrop, new MouseEvent(type, { bubbles: true, button: 0 }));

 fireEvent.click(document.body); }]) {
      fireEvent.click(control);
      await waitFor(() => expect(layer()?.querySelector(kind.ready)).not.toBeNull());
      close();
      await waitFor(() => expect(document.querySelector(".visual-block")?.contains(document.querySelector(kind.ready))).toBe(true));
      await waitFor(() => expect(document.activeElement).toBe(control));
      expect(control.getAttribute("aria-pressed")).toBe("false");
    }
  });

  it("vf1_opening_and_leaving_write_no_text", async () => {
    const { app, control, layer } = await open(kind);

    fireEvent.click(control);
    await waitFor(() => expect(layer()).not.toBeNull());
    fireEvent.click(must(must(layer()).querySelector("button")));
    await waitFor(() => expect(layer()).toBeNull());
    expect(app.calls.filter((call) => call.method === "pad.write")).toHaveLength(0);
  });
});

describe.each(kinds.filter((kind) => kind.language !== "mermaid"))("vf3 the wheel over an embed: $language", (kind) => {
  const wheelOver = (target: Element) => {
    const heard = vi.fn((event: Event) => event.preventDefault());

    // listener-owner: the target goes with the Pad that `cleanup` unmounts.
    target.addEventListener("wheel", heard);

    return { heard, scrolls: (ctrlKey = false) => target.dispatchEvent(new WheelEvent("wheel", { bubbles: true, cancelable: true, deltaY: 40, ctrlKey })) };
  };

  it("vf3_the_wheel_scrolls_the_pad_until_a_press_or_focus_inside_the_canvas_and_escape_gives_it_back", async () => {
    await open(kind);
    const ready = must(document.querySelector(kind.ready));
    const surface = must(document.querySelector<HTMLElement>(kind.surface));
    const { heard, scrolls } = wheelOver(ready);

    expect([scrolls(), scrolls(true)]).toEqual([true, true]);
    expect(heard).not.toHaveBeenCalled();

    fireEvent.pointerDown(ready);
    expect([scrolls(), scrolls(true)]).toEqual([false, false]);

    fireEvent.keyDown(must(document.activeElement), { key: "Escape" });
    expect(scrolls()).toBe(true);

    surface.focus();
    expect(scrolls()).toBe(false);
    expect(heard).toHaveBeenCalledTimes(3);
  });

  it("vf3_non_canvas_focus_and_presses_do_not_capture_the_wheel", async () => {
    const { control } = await open(kind);
    const ready = must(document.querySelector(kind.ready));
    const { heard, scrolls } = wheelOver(ready);

    control.focus();
    expect(scrolls()).toBe(true);
    fireEvent.pointerDown(control);
    expect(scrolls()).toBe(true);

    for (const selector of kind.nonCanvas) {
      const node = must(document.querySelector<HTMLElement>(selector));

      if (node instanceof HTMLButtonElement) node.focus();
      fireEvent.pointerDown(node);
      expect(scrolls(), selector).toBe(true);
    }

    expect(heard).not.toHaveBeenCalled();

    fireEvent.pointerDown(ready);
    expect(scrolls()).toBe(false);

    fireEvent.pointerDown(must(document.querySelector(must(kind.nonCanvas[0]))));
    expect(scrolls()).toBe(true);
    expect(heard).toHaveBeenCalledTimes(1);
  });

  it("vf3_in_full_screen_the_embed_always_takes_the_wheel", async () => {
    const { control, layer } = await open(kind);

    fireEvent.click(control);
    await waitFor(() => expect(layer()?.querySelector(kind.ready)).not.toBeNull());

    if (document.activeElement instanceof HTMLElement) document.activeElement.blur();

    const { heard, scrolls } = wheelOver(must(must(layer()).querySelector(kind.ready)));

    expect(scrolls()).toBe(false);
    expect(heard).toHaveBeenCalledTimes(1);
    fireEvent.keyDown(must(layer()), { key: "Escape" });
    await waitFor(() => expect(layer()).toBeNull());
    await waitFor(() => expect(document.activeElement).toBe(control));
    expect(scrolls()).toBe(true);
  });
});

const nonCanvasKinds = [
  { language: "pick", text: "agent: a\n--- First\n| A |\n| --- |\n| 1 |\n--- Second\n| B |\n| --- |\n| 2 |", ready: ".pick-option" },
  { language: "toy", text: "agent: a\nmodel: retry\ntitle: Retry\nattempts: 3 | 1..5\nwait: 100 ms | 50..500 step 50", ready: ".toy-use" },
];

describe.each(nonCanvasKinds)("vf3 non-canvas visual kind: $language", (kind) => {
  it("vf3_non_canvas_visual_kinds_never_capture_the_wheel", async () => {
    await openShelf([padOf("note", AGENT, `intro\n\n\`\`\`${kind.language}\n${kind.text}\n\`\`\`\n`)]);
    await openPad("note");
    await waitFor(() => expect(document.querySelector(kind.ready)).not.toBeNull());

    const block = must(document.querySelector<HTMLElement>(".visual-block"));
    const target = must(document.querySelector<HTMLElement>(kind.ready));
    const reached = vi.fn();

    // listener-owner: the target goes with the Pad that `cleanup` unmounts.
    target.addEventListener("wheel", reached);

    expect(block.hasAttribute("tabindex")).toBe(false);
    fireEvent.pointerDown(target);
    expect(document.activeElement).not.toBe(block);
    expect(target.dispatchEvent(new WheelEvent("wheel", { bubbles: true, cancelable: true, deltaY: 40 }))).toBe(true);
    expect(reached).toHaveBeenCalledTimes(1);
  });
});

describe("vf2 the full-screen tests do not depend on each other", () => {
  it("vf2_opening_and_leaving_write_no_text_passes_after_the_close_test", async () => {
    const kind = must(kinds[0]);
    const first = await open(kind);

    fireEvent.click(first.control);
    await waitFor(() => expect(first.layer()).not.toBeNull());
    const backdrop = must(document.querySelector(".app-dialog-backdrop"));

    for (const type of ["pointerdown", "mousedown", "pointerup", "mouseup", "click"]) fireEvent(backdrop, new MouseEvent(type, { bubbles: true, button: 0 }));
    fireEvent.click(document.body);
    await waitFor(() => expect(first.layer()).toBeNull());
    cleanup();

    const { app, control, layer } = await open(kind);

    fireEvent.click(control);
    await waitFor(() => expect(layer()).not.toBeNull());
    fireEvent.click(must(must(layer()).querySelector("button")));
    await waitFor(() => expect(layer()).toBeNull());
    expect(app.calls.filter((call) => call.method === "pad.write")).toHaveLength(0);
  });
});

describe("vf1 the statechart camera", () => {
  it("vf1_the_statechart_refits_to_the_layer_and_back_to_its_own_camera", async () => {
    const { control, layer } = await open(must(kinds[2]));

    panner.setViewport.mockClear();
    fireEvent.click(control);
    await waitFor(() => expect(layer()?.querySelector(".statechart-state")).not.toBeNull());
    await waitFor(() => expect(panner.setViewport).toHaveBeenCalledTimes(1));
    fireEvent.keyDown(must(layer()), { key: "Escape" });
    await waitFor(() => expect(panner.setViewport).toHaveBeenCalledTimes(2));
    expect(panner.setViewport.mock.lastCall?.[0]).toEqual({ x: 7, y: 7, zoom: 2 });
  });
});
