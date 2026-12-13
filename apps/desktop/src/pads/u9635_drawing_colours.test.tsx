import { cleanup, fireEvent, screen, waitFor } from "@solidjs/testing-library";
import { createElement } from "react";
import { createActor, createMachine } from "xstate";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { AGENT, openPad, openShelf, openWalk, padOf } from "./padsFixture";
import { USER } from "../testing/nodes";
import type { CanvasApi, CanvasElement, CanvasProps } from "./drawingBlock";
import { canvasColour, contrast, drawingTones, drawnByDarkCanvas, inkOn, mapSceneColours, padDrawingColour, unmapColours } from "./drawingColours";
import type { ColourRecord, DrawingTheme } from "./drawingColours";
import type { MermaidApi } from "./mermaidBlock";
import type { Layout, StatechartApi } from "./statechartBlock";
import { bundledRenderers, useRenderers } from "./visualKinds";

const THEMES = {
  light: { "--ground": "#fcfcfc", "--text": "#202020", "--grey": "#8d8d8d", "--pad-blue": "#0d74ce", "--pad-green": "#203c25", "--pad-amber": "#4f3422", "--pad-purple": "#8145b5", "--red": "#ce2c31" },
  dark: { "--ground": "#111111", "--text": "#eeeeee", "--grey": "#7b7b7b", "--pad-blue": "#70b8ff", "--pad-green": "#b2ddb5", "--pad-amber": "#ffe7b3", "--pad-purple": "#d19dff", "--red": "#ff9592" },
} as const satisfies Record<DrawingTheme, Record<string, string>>;

const setTheme = (theme: DrawingTheme) => {
  for (const [name, value] of Object.entries<string>(THEMES[theme])) document.documentElement.style.setProperty(name, value);
};

const must = <T,>(value: T | null | undefined): T => {
  if (value === null || value === undefined) throw new Error("missing");

  return value;
};

const rgb = (colour: string): [number, number, number] => [parseInt(colour.slice(1, 3), 16), parseInt(colour.slice(3, 5), 16), parseInt(colour.slice(5, 7), 16)];

const asCss = (colour: string) => Object.assign(document.createElement("i"), { style: { color: colour } }).style.color;

const tones = (theme: DrawingTheme) => Object.entries<string>(THEMES[theme]).filter(([name]) => [...drawingTones, "--ground"].includes(name)).map(([, value]) => value);

window.matchMedia ??= (query) => ({ matches: false, media: query, onchange: null, addListener: () => undefined, removeListener: () => undefined, addEventListener: () => undefined, removeEventListener: () => undefined, dispatchEvent: () => false });

const rendered: string[] = [];

const mermaid: MermaidApi = {
  initialize: () => undefined,
  parse: async () => undefined,
  render: async (_id, text) => (rendered.push(text), { svg: "<svg><text>drawn</text></svg>" }),
};

let props: CanvasProps | undefined;

const scene: CanvasElement[] = [
  { id: "box", version: 1, backgroundColor: "#d4f4dd", strokeColor: "#1e1e1e" },
  { id: "label", version: 1, strokeColor: "#1e1e1e", containerId: "box" },
  { id: "plain", version: 1, backgroundColor: "transparent", strokeColor: "#1e1e1e" },
];

const canvas: CanvasApi = {
  convertToExcalidrawElements: (skeleton) => skeleton.map((element) => ({ ...element, id: String(element.id), version: 1 })),
  exportToSvg: async () => "",
  fromMermaid: async () => scene,
  restoreElements: (stored) => stored.map((element) => ({ ...element, id: String(element.id), version: element.version ?? 1 })),
  Excalidraw: (next) => {
    props = next;

    return createElement("div", { "data-testid": "canvas" });
  },
};

beforeEach(() => {
  setTheme("light");
  useRenderers({ ...bundledRenderers, mermaid: async () => mermaid, canvas: async () => canvas });
});

afterEach(() => {
  cleanup();
  useRenderers(bundledRenderers);
  rendered.length = 0;
  props = undefined;
});

const source = "graph TD\nA{Go}-->B[Stop]\nstyle A fill:#d4f4dd,stroke:#1e1e1e,stroke-width:2px\nclassDef warm fill:peachpuff,color:#000\nclass B warm";

const mermaidPad = `\`\`\`mermaid\n${source}\n\`\`\`\n`;

const fills = (text: string) => [...text.matchAll(/fill:([^,\n]+)/g)].map((found) => found[1]);

describe("u9635a one mapping turns an Agent colour into a Pad tone and the ink on it", () => {
  it("u9635a_an_agent_colour_maps_to_a_pad_tone", () => {
    for (const theme of ["light", "dark"] as const) {
      setTheme(theme);
      const hex: Record<string, string> = THEMES[theme];

      expect(padDrawingColour("#d4f4dd")).toMatchObject({ fill: hex["--pad-green"], tone: true });
      expect(padDrawingColour("lightblue")?.fill).toBe(hex["--pad-blue"]);
      expect(padDrawingColour("#ffffff")).toMatchObject({ fill: hex["--ground"], tone: false });
      expect(padDrawingColour("#888888")?.fill).toBe(hex["--ground"]);
      expect(padDrawingColour("#d4f4dd")).toEqual(padDrawingColour("#d4f4dd"));
    }
  });

  it("u9635a_the_ink_meets_aa_on_every_tone_in_both_themes", () => {
    for (const theme of ["light", "dark"] as const) {
      setTheme(theme);

      for (const agent of ["#e53935", "#ff0000", "#00ff00", "#2196f3", "#ffeb3b", "#ffa000", "#9c27b0", "#ffe5d0", "#ffffff", "#000000", "#999999"]) {
        const mapped = must(padDrawingColour(agent));

        expect(contrast(rgb(mapped.ink), rgb(mapped.fill))).toBeGreaterThanOrEqual(4.5);
        expect(tones(theme)).toContain(mapped.fill);
      }
    }
  });

  it("u9635a_an_unmappable_colour_keeps_todays_look", () => {
    for (const agent of ["transparent", "not-a-colour", "", "#ffffff00", "var(--x)"]) expect(padDrawingColour(agent)).toBeNull();
  });

  it("u9635a_the_dark_canvas_draws_each_tone_with_an_ink_that_meets_aa", () => {
    setTheme("dark");

    for (const tone of tones("dark")) {
      const drawn = rgb(drawnByDarkCanvas(canvasColour(must(tone), "dark")));

      // A tone the canvas filter cannot reach is drawn as its nearest, no darker or lighter than a step.
      expect(Math.abs(contrast(drawn, [0, 0, 0]) - contrast(rgb(must(tone)), [0, 0, 0]))).toBeLessThan(2);
      expect(contrast(rgb(inkOn(drawn)), drawn)).toBeGreaterThanOrEqual(4.5);
    }
  });
});

describe("u9635b every block that draws an Agent colour draws it through that mapping", () => {
  it("u9635b_a_mermaid_agent_fill_draws_as_a_pad_tone", async () => {
    setTheme("dark");
    await openShelf([padOf("note", AGENT, mermaidPad)]);
    await openPad("note");

    await waitFor(() => expect(rendered).toHaveLength(1));
    const drawn = must(rendered[0]);
    const green = must(padDrawingColour("#d4f4dd"));

    expect(fills(drawn)).toEqual([green.fill, must(padDrawingColour("peachpuff")).fill]);
    expect(drawn).toContain(`color:${green.ink}`);
    expect(drawn).not.toMatch(/d4f4dd|peachpuff|color:#000(?!\w)/);
    expect(drawn).toContain("stroke:#1e1e1e,stroke-width:2px");
    expect(drawn).toContain("A{Go}-->B[Stop]");
  });

  it("u9635b_a_drawing_agent_fill_draws_as_a_pad_tone", async () => {
    const stored = JSON.stringify({ type: "excalidraw", version: 2, elements: scene.map((element) => ({ ...element, type: "rectangle" })) });

    await openShelf([padOf("note", AGENT, `\`\`\`excalidraw\n${stored}\n\`\`\`\n`)]);
    await openWalk("note");
    await screen.findByTestId("canvas");
    const [box, label, plain] = must(props).initialData.elements;
    const green = must(padDrawingColour("#d4f4dd"));

    expect(box?.backgroundColor).toBe(green.fill);
    expect(contrast(rgb(must(must(label).strokeColor)), rgb(must(must(box).backgroundColor)))).toBeGreaterThanOrEqual(4.5);
    expect(plain).toMatchObject({ backgroundColor: "transparent", strokeColor: "#1e1e1e" });
    expect(must(props).initialData.elements.some((element) => element.backgroundColor === "#d4f4dd")).toBe(false);
  });

  it("u9635b_a_statechart_agent_fill_draws_as_a_pad_tone", async () => {
    setTheme("dark");

    const statechart: StatechartApi = {
      // SAFETY: the config is a plain states map with string targets, which `createMachine` accepts.
      createMachine: (config) => () => createActor(createMachine(config as never)),
      layout: async (boxes): Promise<Layout> => ({ width: 100, height: 100, boxes: Object.fromEntries(boxes.map(([id], at) => [id, { x: at * 10, y: 0 }])), routes: {}, labels: {} }),
      // SAFETY: the block calls only `update`, `setViewport`, `scaleBy` and `destroy` of the panner.
      XYPanZoom: (() => ({ update: () => undefined, destroy: () => undefined, setViewport: async () => true, scaleBy: async () => true })) as never,
      // SAFETY: the block reads only x, y and zoom from the viewport.
      getViewportForBounds: (() => ({ x: 0, y: 0, zoom: 1 })) as never,
      // SAFETY: "free" is a member of the panner's scroll modes.
      panOnScrollMode: "free" as never,
    };

    useRenderers({ ...bundledRenderers, statechart: async () => statechart });
    const chart = { summary: "s", writtenBy: "a", rules: [], states: [{ id: "a", label: "Green", colour: "#d4f4dd", values: {}, breaks: [] }, { id: "b", label: "Plain", values: {}, breaks: [] }], start: "a", steps: [{ from: "a", to: "b", label: "go" }], stopped: "" };

    await openShelf([padOf("note", AGENT, `\`\`\`statechart\n${JSON.stringify(chart)}\n\`\`\`\n`)]);
    await openPad("note");
    await waitFor(() => expect(document.querySelector(".statechart-state[data-state=a]")).not.toBeNull());
    const green = must(padDrawingColour("#d4f4dd"));
    const box = must(document.querySelector<HTMLElement>(".statechart-state[data-state=a]"));

    expect(box.style.backgroundColor).toBe(asCss(green.fill));
    expect(box.style.color).toBe(asCss(green.ink));
    expect(must(document.querySelector<HTMLElement>(".statechart-state[data-state=b]")).style.backgroundColor).toBe("");
  });

  it("u9635b_a_pick_option_draws_its_agent_fill_as_a_pad_tone", async () => {
    const pick = `\`\`\`\`\`pick\n--- Flow\n\`\`\`\`mermaid\n${source}\n\`\`\`\`\n--- Plain\n\`\`\`\`mermaid\ngraph TD\nX-->Y\n\`\`\`\`\n\`\`\`\`\`\n`;

    await openShelf([padOf("note", AGENT, pick)]);
    await openPad("note");

    await waitFor(() => expect(rendered.length).toBeGreaterThan(0));
    expect(rendered[0]).not.toMatch(/d4f4dd|peachpuff/);
    expect(rendered[0]).toContain(`fill:${must(padDrawingColour("#d4f4dd")).fill}`);
  });
});

describe("u9635c the stored block stays byte-exact", () => {
  it("u9635c_drawing_an_agent_colour_leaves_the_block_bytes_unchanged", async () => {
    const text = `${mermaidPad}\ntrailing  \n`;
    const { app, connected, state } = await openShelf([padOf("note", USER, text)]);
    const field = await openPad("note");

    await waitFor(() => expect(document.querySelector(".visual-mermaid svg")).not.toBeNull());
    fireEvent.focusOut(field);
    connected.padCentre.close();

    await new Promise((done) => setTimeout(done, 0));
    expect(app.calls.filter((call) => call.method === "pad.write")).toHaveLength(0);
    expect(state.pads[0]?.text).toBe(text);
  });

  it("u9635c_a_saved_scene_keeps_the_agent_colours_the_user_did_not_change", () => {
    const record: ColourRecord = new Map();
    const shown = mapSceneColours(scene, "dark", record);
    const edited = shown.map((element) => (element.id === "label" ? { ...element, strokeColor: "#ff0000" } : element));

    expect(shown[0]?.backgroundColor).not.toBe("#d4f4dd");
    expect(unmapColours(edited, record).map((element) => [element.backgroundColor, element.strokeColor])).toEqual([["#d4f4dd", "#1e1e1e"], [undefined, "#ff0000"], ["transparent", "#1e1e1e"]]);
  });
});
