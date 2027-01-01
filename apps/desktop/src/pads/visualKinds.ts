import { createElement } from "react";
import { loadLayout } from "../ui/graphLayout";
import type { CanvasApi } from "./drawingBlock";
import { mountDrawing } from "./drawingBlock";
import type { MermaidApi } from "./mermaidBlock";
import { mountMermaid } from "./mermaidBlock";
import { mountPick } from "./pickBlock";
import { mountToy } from "./toyBlock";
import type { BlockPick, BlockSend } from "./blockSend";
import type { Controls, StatechartApi } from "./statechartBlock";
import { mountStatechart } from "./statechartBlock";
import { notDrawn, showUnreadable } from "./visualBlocks";
import type { VisualKind, VisualMount } from "./visualBlocks";

export type Renderers = {
  mermaid(): Promise<MermaidApi>;
  canvas(): Promise<CanvasApi>;
  statechart(): Promise<StatechartApi>;
};

export const bundledRenderers: Renderers = {
  statechart: async () => {
    const [{ createMachine, createActor }, layout, { XYPanZoom, getViewportForBounds, PanOnScrollMode }] = await Promise.all([import("xstate"), loadLayout(), import("@xyflow/system")]);

    return {
      createMachine: (config) => {
        // SAFETY: the config is a plain states map with string targets, which `createMachine` accepts.
        const machine = createMachine(config as never);

        return () => createActor(machine);
      },
      layout,
      XYPanZoom,
      getViewportForBounds,
      panOnScrollMode: PanOnScrollMode.Free,
    };
  },
  mermaid: async () => {
    const { default: mermaid } = await import("mermaid");

    return {
      initialize: (config) => mermaid.initialize(config),
      parse: async (text) => {
        await mermaid.parse(text);
      },
      render: (id, text) => mermaid.render(id, text),
    };
  },
  canvas: async () => {
    const [module] = await Promise.all([import("@excalidraw/excalidraw"), import("@excalidraw/excalidraw/index.css").then(() => import("./excalidraw.css"))]);

    return {
      // SAFETY: CanvasProps lists the props this Pad passes, each a subset of what Excalidraw accepts and reports.
      Excalidraw: (props) => createElement(module.Excalidraw, props as never),
      // SAFETY: a skeleton is Excalidraw's own input shape, and its output elements all carry `id` and `version`.
      convertToExcalidrawElements: (skeleton, options) => module.convertToExcalidrawElements(skeleton as never, options),
      // SAFETY: stored elements are Excalidraw's own output, and restoring them keeps `id` and `version`.
      restoreElements: (elements) => module.restoreElements(elements as never, null) as never,
      exportToSvg: async (elements) =>
        // SAFETY: the elements are Excalidraw's own output, as in `restoreElements`.
        new XMLSerializer().serializeToString(await module.exportToSvg({ elements: elements as never, appState: { exportBackground: true, viewBackgroundColor: "#ffffff" }, files: null })),
      fromMermaid: async (text) => {
        const { parseMermaidToExcalidraw } = await import("@excalidraw/mermaid-to-excalidraw");
        const { elements } = await parseMermaidToExcalidraw(text);

        // SAFETY: the converter's output is a skeleton, and Excalidraw's own expansion gives it ids and versions.
        return module.convertToExcalidrawElements(elements as never, { regenerateIds: false });
      },
    };
  },
};

const lazy = <Api>(load: () => Promise<Api>, mount: (api: Api) => VisualMount): VisualMount => (host, context) => {
  let release: (() => void) | undefined;
  let live = true;

  void load()
    .then((api) => {
      if (live) release = mount(api)(host, context);
    })
    .catch((failure: Error) => {
      if (live) release = showUnreadable(host, context.text, notDrawn(failure));
    });

  return () => {
    live = false;
    release?.();
  };
};

let renderers = bundledRenderers;

export const useRenderers = (next: Renderers) => {
  renderers = next;
};

export const emptyDrawing = { language: "excalidraw", body: '{"type":"excalidraw","version":2,"elements":[]}' };

export const currentRenderers = () => renderers;

export const statechartMount = (controls: Controls, ask?: BlockSend): VisualMount => lazy(renderers.statechart, (api) => mountStatechart(api, controls, ask));

const drawnKinds = (ask?: BlockSend) =>
  new Map<string, VisualKind>([
    ["mermaid", { fullScreen: true, textWhenFocused: true, mount: lazy(renderers.mermaid, mountMermaid) }],
    ["statechart", { fullScreen: true, textWhenFocused: false, wheelSurface: ".statechart-pane", mount: lazy(renderers.statechart, (api) => mountStatechart(api, undefined, ask)) }],
    ["excalidraw", { fullScreen: true, textWhenFocused: false, wheelSurface: ".visual-drawing-surface", mount: lazy(renderers.canvas, mountDrawing) }],
  ]);

export const visualKinds = (send: BlockSend = (_agent, _text, show) => { show({ kind: "nobody" }); }, record?: BlockPick) => {
  const kinds = drawnKinds(send);

  kinds.set("pick", { textWhenFocused: false, mount: mountPick(() => drawnKinds(), send, record) });
  kinds.set("toy", { textWhenFocused: false, mount: mountToy(send) });

  return kinds;
};
