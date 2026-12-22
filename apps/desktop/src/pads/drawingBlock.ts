import { appDark, followAppAppearance } from "../settings/preferences";
import { followPlace } from "../ui/followPlace";
import { boxesOf, boxTargets, drawnSource } from "./boxLines";
import { copy } from "./copy";
import { mapSceneColours, unmapColours } from "./drawingColours";
import type { ColourRecord } from "./drawingColours";
import { createElement } from "react";
import type { ComponentType } from "react";
import { createRoot } from "react-dom/client";
import * as v from "valibot";
import { showUnreadable } from "./visualBlocks";
import type { VisualMount } from "./visualBlocks";

export type CanvasElement = { id: string; version: number; isDeleted?: boolean; x?: number; y?: number; width?: number; height?: number; backgroundColor?: string; strokeColor?: string; containerId?: string | null };

export type CanvasView = { scrollX: number; scrollY: number; zoom: { value: number } };

export type CanvasProps = {
  initialData: { elements: CanvasElement[]; scrollToContent: boolean };
  viewModeEnabled: boolean;
  zenModeEnabled: boolean;
  theme: "light" | "dark";
  UIOptions: { canvasActions: Record<string, boolean> };
  onChange(elements: readonly CanvasElement[], view?: CanvasView): void;
  excalidrawAPI(api: { refresh(): void; updateScene(scene: { elements?: readonly CanvasElement[]; appState?: CanvasView }): void; scrollToContent(target: readonly CanvasElement[], options: { fitToViewport: boolean; viewportZoomFactor: number }): void }): void;
};

export type CanvasApi = {
  Excalidraw: ComponentType<CanvasProps>;
  convertToExcalidrawElements(skeleton: Skeleton[], options: { regenerateIds: false }): CanvasElement[];
  /** Loads full elements a stored scene holds, keeping their bindings; converting them again would detach every arrow. */
  restoreElements(elements: Skeleton[]): CanvasElement[];
  exportToSvg(elements: CanvasElement[]): Promise<string>;
  fromMermaid(text: string): Promise<CanvasElement[]>;
};

export type Skeleton = { type: string; id?: string | undefined; version?: number | undefined };

const Scene = v.object({ type: v.literal("excalidraw"), elements: v.array(v.looseObject({ type: v.string(), id: v.optional(v.string()), version: v.optional(v.number()) })) });

const parse = (text: string) => {
  const scene = v.safeParse(Scene, JSON.parse(text));

  if (!scene.success) throw new Error(copy.notAnExcalidrawScene);

  return scene.output.elements;
};

const isStored = (elements: Skeleton[]) => elements.length > 0 && elements.every((element) => element.version !== undefined);

const signature = (elements: readonly CanvasElement[]) => elements.map((element) => `${element.id}:${element.version}`).join(",");

const isScene = (text: string) => text.trimStart().startsWith("{");

const sceneElements = (canvas: CanvasApi, text: string) => {
  const skeleton = parse(text);

  return isStored(skeleton) ? canvas.restoreElements(skeleton) : canvas.convertToExcalidrawElements(skeleton, { regenerateIds: false });
};

export const exportDrawing = async (canvas: CanvasApi, text: string) => {
  const elements = isScene(text) ? sceneElements(canvas, text) : await canvas.fromMermaid(drawnSource(text));

  return canvas.exportToSvg(elements.filter((element) => !element.isDeleted));
};

export const mountDrawing = (canvas: CanvasApi): VisualMount => (host, { text, readonly, replace }) => {
  let root: ReturnType<typeof createRoot> | undefined;
  let stopAppearance: (() => void) | undefined;
  let stopPlace: (() => void) | undefined;
  // Loading may touch versions; only the user's own gesture counts as an edit.
  let touched = false;
  let editing = false;
  let render = () => {};

  const record: ColourRecord = new Map();
  let drawn: CanvasElement[] = [];
  let shownTheme: "light" | "dark" | undefined;

  const frame = document.createElement("div");
  const surface = document.createElement("div");

  frame.className = "visual-drawing-frame";
  surface.className = "visual-drawing-surface";
  frame.append(surface);
  const edit = document.createElement("button");

  const setEditing = (next: boolean) => {
    if (editing === next) return;
    editing = next;
    edit.hidden = next;
    host.classList.toggle("visual-drawing-editing", next);
    render();

    if (next) requestAnimationFrame(() => host.querySelector<HTMLElement>(".excalidraw")?.focus());

    // listener-owner: removed when Edit ends and on release
    if (next) document.addEventListener("pointerdown", outside, true);
    else document.removeEventListener("pointerdown", outside, true);
  };

  const outside = (event: PointerEvent) => {
    if (!(event.target instanceof Node) || !host.contains(event.target)) setEditing(false);
  };

  const escape = (event: KeyboardEvent) => {
    if (event.key !== "Escape" || !editing) return;
    event.stopPropagation();
    setEditing(false);
    edit.focus();
  };

  let live = true;

  const down = () => {
    touched = true;
  };

  host.classList.add("visual-drawing");
  host.addEventListener("pointerdown", down);
  host.addEventListener("keydown", () => (touched = true));
  // listener-owner: the mount's release function removes it
  host.addEventListener("keydown", escape, true);

  edit.type = "button";
  edit.dataset.button = "quiet";
  edit.className = "visual-drawing-edit";
  edit.textContent = copy.editDrawing;
  edit.hidden = readonly;
  // listener-owner: the mount's release function removes it
  edit.addEventListener("click", () => setEditing(true));
  host.append(frame);

  if (!readonly) frame.append(edit);

  const fail = () => showUnreadable(host, text, copy.notAnExcalidrawScene);

  const show = (elements: CanvasElement[]) => {
    let last = signature(elements);
    let fitted = false;
    let view: CanvasView = { scrollX: 0, scrollY: 0, zoom: { value: 1 } };
    let api: Parameters<CanvasProps["excalidrawAPI"]>[0] | undefined;
    let handle: Parameters<CanvasProps["excalidrawAPI"]>[0] | undefined;

    const initialData = (theme: "light" | "dark") => ({ elements: mapSceneColours(drawn, theme, record), scrollToContent: true });

    drawn = elements;
    root = createRoot(surface);

    render = () => {
      const theme = appDark() ? "dark" : "light";

      if (shownTheme !== undefined && shownTheme !== theme) api?.updateScene({ elements: mapSceneColours(drawn, theme, record) });
      shownTheme = theme;
      root?.render(
      createElement(canvas.Excalidraw, {
        initialData: initialData(theme),
        viewModeEnabled: readonly || !editing,
        zenModeEnabled: readonly || !editing,
        theme,
        UIOptions: { canvasActions: { loadScene: false, saveToActiveFile: false, export: false, saveAsImage: false } },
        excalidrawAPI: (next) => {
          api = next;

          if (live) stopPlace ??= followPlace(surface, () => api?.refresh());

          handle ??= fitted ? undefined : next;
        },
        onChange: (current, next) => {
          // Excalidraw's constructor-time scroll is lost and measures the window; fit once the canvas has mounted and been measured.
          // The scene fills 60% of the canvas. The canvas is a fixed 360 px, so the 20% left above and below is 72 px, clear of Excalidraw's 57 px footer and its toolbar.
          if (handle) {
            handle.scrollToContent(elements, { fitToViewport: true, viewportZoomFactor: 0.6 });
            handle = undefined;
            fitted = true;
          }

          if (next) view = next;
          mark();

          if (readonly) return;

          if (!touched) {
            last = signature(current);

            return;
          }

          if (signature(current) === last) return;
          last = signature(current);
          // Visual slots preserve their own widget on this transaction; capture every scene
          // immediately so navigation or reload during a gesture cannot lose it.
          drawn = unmapColours(current, record).filter((element) => !element.isDeleted);
          replace(JSON.stringify({ type: "excalidraw", version: 2, elements: drawn }));
        },
      }),
      );
    };

    let inline: CanvasView | undefined;

    // listener-owner: the host belongs to this block, which the Pad drops with it.
    host.addEventListener("visual-full", (event) => {
      const open = event instanceof CustomEvent && event.detail?.open === true;

      if (open) inline ??= { ...view };
      requestAnimationFrame(() => {
        api?.refresh();
        requestAnimationFrame(() => {
          if (open) api?.scrollToContent(elements, { fitToViewport: true, viewportZoomFactor: 0.9 });
          else if (inline) {
            api?.updateScene({ appState: inline });
            inline = undefined;
          }
        });
      });
    });

    const { mark } = boxTargets({ host, surface, elements, boxes: isScene(text) ? new Map() : boxesOf(text), view: () => view, editing: () => editing });

    render();
    stopAppearance = followAppAppearance(render);
  };

  if (isScene(text)) {
    try {
      show(sceneElements(canvas, text));
    } catch {
      fail();
    }
  } else {
    canvas.fromMermaid(drawnSource(text)).then(
      (elements) => {
        if (live) show(elements);
      },
      () => {
        if (live) fail();
      },
    );
  }

  return () => {
    live = false;
    document.removeEventListener("pointerdown", outside, true);
    stopAppearance?.();
    stopPlace?.();
    // Unmounting during React's own render pass throws; defer it.
    queueMicrotask(() => root?.unmount());
  };
};
