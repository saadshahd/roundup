import type { ITerminalAddon, Terminal } from "@xterm/xterm";
import type { WebglAddon } from "@xterm/addon-webgl";

export type RendererAddon = ITerminalAddon & Pick<WebglAddon, "onContextLoss"> & Partial<Pick<WebglAddon, "clearTextureAtlas" | "onAddTextureAtlasCanvas">>;

/** Sizes the renderer's own canvases to 0×0, then disposes it. WebKit keeps a WebGL context's drawing buffers until its canvas is collected, and ignores a resize once the context is lost, so the canvases shrink while the context is alive, before xterm's dispose loses it. The atlas page is shared by every Terminal with the same font and colours, so xterm frees it when the last owner leaves. */
export const releaseWebgl = (terminal: Pick<Terminal, "element">, addon: RendererAddon): void => {
  for (const canvas of terminal.element?.querySelectorAll("canvas") ?? []) { canvas.width = 0; canvas.height = 0; }

  addon.dispose();
};

/** Clears the texture atlas once writes stop for `idleMs`, when it grew meanwhile: a replay fills it with glyphs of lines long scrolled out, and a cleared atlas refills with the viewport's alone. It holds the addon it watches weakly: a released addon keeps its canvases and WebGL buffers while anything reaches it. */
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

/** Which renderer draws one Terminal. `arabic` is the DOM renderer for good: WebGL clips long shaped Arabic runs. */
export type Renderer = { kind: "dom" } | { kind: "webgl"; addon: RendererAddon } | { kind: "arabic" } | { kind: "parked" };

export const leaveWebgl = (terminal: Pick<Terminal, "element">, renderer: Renderer, to: "dom" | "parked"): Renderer => {
  if (renderer.kind !== "webgl") return renderer;

  releaseWebgl(terminal, renderer.addon);

  return { kind: to };
};

/** Loads the WebGL renderer, or leaves the DOM renderer and says so once through `warn`. Returns whether WebGL is in use. */
export const attachRenderer = (
  terminal: Pick<Terminal, "loadAddon">,
  createWebgl: () => RendererAddon,
  warn: (message: string) => void,
  lost?: () => void,
): boolean => {
  try {
    const webgl = createWebgl();

    terminal.loadAddon(webgl);
    // Past the webview's context limit the oldest context is lost; its Terminal falls back to the DOM renderer.
    webgl.onContextLoss(() => { webgl.dispose(); lost?.(); });

    return true;
  } catch (failure) {
    if (!(failure instanceof Error)) throw failure;

    warn(`WebGL renderer unavailable, using the DOM renderer: ${failure.message}`);

    return false;
  }
};

/** `attachRenderer`, answering with the Renderer in use. */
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

/** Each Arabic string needing shaping, spaces between words included. */
export const arabicRuns = (text: string): [number, number][] =>
  // WebGL gives joined cells a fake codepoint but rasterizes one-character strings as ordinary glyphs.
  // Leaving single characters unjoined avoids a missing glyph and the joined-cell redraw cache leak.
  [...text.matchAll(ARABIC_RUN)].flatMap<[number, number]>(match => match[0].length > 1 ? [[match.index, match.index + match[0].length]] : []);
