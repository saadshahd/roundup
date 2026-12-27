import type { ITerminalAddon, Terminal } from "@xterm/xterm";
import type { WebglAddon } from "@xterm/addon-webgl";

export type RendererAddon = ITerminalAddon & Pick<WebglAddon, "onContextLoss"> & Partial<Pick<WebglAddon, "clearTextureAtlas" | "onAddTextureAtlasCanvas">>;

export const releaseWebgl = (terminal: Pick<Terminal, "element">, addon: RendererAddon): void => {
  for (const canvas of terminal.element?.querySelectorAll("canvas") ?? []) { canvas.width = 0; canvas.height = 0; }

  addon.dispose();
};

export const atlasTrimmer = (terminal: Pick<Terminal, "element">, current: () => Renderer, idleMs: number) => {
  let timer: ReturnType<typeof setTimeout> | undefined;
  let grown = false;
  let watched: WeakRef<RendererAddon> | undefined;
  let subscription: { dispose(): void } | undefined;

  const wrote = () => {
    const drawing = current();

    if (drawing.kind === "webgl" && drawing.addon !== watched?.deref()) {
      subscription?.dispose();
      watched = new WeakRef(drawing.addon);
      subscription = drawing.addon.onAddTextureAtlasCanvas?.(() => { grown = true; });
    }

    clearTimeout(timer);
    timer = setTimeout(() => {
      const idle = current();

      if (grown && idle.kind === "webgl") idle.addon.clearTextureAtlas?.();

      grown = false;
    }, idleMs);
  };

  const dispose = () => {
    const drawing = current();

    clearTimeout(timer);
    subscription?.dispose();

    if (drawing.kind === "webgl") releaseWebgl(terminal, drawing.addon);
  };

  return { wrote, dispose };
};

export type Renderer = { kind: "dom" } | { kind: "webgl"; addon: RendererAddon } | { kind: "arabic" } | { kind: "parked" };

export const leaveWebgl = (terminal: Pick<Terminal, "element">, renderer: Renderer, to: "dom" | "parked"): Renderer => {
  if (renderer.kind !== "webgl") return renderer;

  releaseWebgl(terminal, renderer.addon);

  return { kind: to };
};

type LinkLayers = RendererAddon & { _renderer?: { _renderLayers: { _refreshCharAtlas(): void }[] } };

const keepOneAtlas = (addon: RendererAddon): void => {
  // SAFETY: pinned addon-webgl 0.20 lets its link layer, which draws only lines, ask for an atlas of another texture size than the renderer's; each frees the other's on every resize and color change.
  for (const layer of (addon as LinkLayers)._renderer?._renderLayers ?? []) layer._refreshCharAtlas = () => {};
};

export const attachRenderer = (
  terminal: Pick<Terminal, "loadAddon">,
  createWebgl: () => RendererAddon,
  warn: (message: string) => void,
  lost?: () => void,
): boolean => {
  try {
    const webgl = createWebgl();

    terminal.loadAddon(webgl);
    keepOneAtlas(webgl);
    webgl.onContextLoss(() => { webgl.dispose(); lost?.(); });

    return true;
  } catch (failure) {
    if (!(failure instanceof Error)) throw failure;

    warn(`WebGL renderer unavailable, using the DOM renderer: ${failure.message}`);

    return false;
  }
};

export const loadWebgl = (
  terminal: Pick<Terminal, "loadAddon">,
  createWebgl: () => RendererAddon,
  warn: (message: string) => void,
  lost?: () => void,
): Renderer => {
  let addon: RendererAddon | undefined;

  return attachRenderer(terminal, () => (addon = createWebgl()), warn, lost) && addon ? { kind: "webgl", addon } : { kind: "dom" };
};

const ARABIC = "؀-ۿݐ-ݿﭐ-﷿ﹰ-﻿";

const ARABIC_RUN = new RegExp(`[${ARABIC}]+(?:[ \\-.,!?:;'"()0-9]+[${ARABIC}]+)*[.,!?:]?`, "g");

export const arabicRuns = (text: string): [number, number][] =>
  [...text.matchAll(ARABIC_RUN)].flatMap<[number, number]>(match => match[0].length > 1 ? [[match.index, match.index + match[0].length]] : []);
