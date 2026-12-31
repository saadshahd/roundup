import { copy as appCopy } from "./copy";
import { showScrollbars } from "../scrollHover";
import { layoutMoving } from "../resize/motion";
import { makeEventListener } from "@solid-primitives/event-listener";
import { debounce } from "@solid-primitives/scheduled";
import { createRoot, createEffect, getOwner, onCleanup, runWithOwner, type Owner } from "solid-js";
import { terminalType, followAppAppearance } from "../settings/preferences";
import { DEFAULT_FONT_SIZE } from "./fontSize";
import { attachLinkGestures, type LinkProbe } from "./linkGestures";
import { terminalTokens, loadDefaultFaces, loadEffectiveFont, remeasureOnceIfFallback, remeasure } from "./fonts";
import { attachNativeMenu } from "./nativeMenu";
import { paintSelection } from "./selectionPaint";
import { arabicRuns, atlasTrimmer, leaveWebgl, loadWebgl, releaseWebgl } from "./renderer";
import type { Renderer, RendererAddon } from "./renderer";
import { keepSelection } from "./reflowSelection";
import type { Printed } from "./links";
import { terminalThemeFor } from "./theme";
import { attachPictures } from "./pictures";
import { refuseDaemonReplies } from "./daemonReplies";
import { attachTurns } from "./turns";
import { playLines } from "./playLines";
import type { PlayLine } from "./playLines";
import type { TurnRows } from "./turns";
import { SerializeAddon } from "@xterm/addon-serialize";
import { createCropFit } from "./cropFit";
import { Unicode11Addon } from "@xterm/addon-unicode11";
import { ClipboardAddon } from "@xterm/addon-clipboard";
import { LigaturesAddon } from "@xterm/addon-ligatures";
import { WebglAddon } from "@xterm/addon-webgl";
import { Terminal } from "@xterm/xterm";
import type { IBufferCell, IMarker, ITerminalOptions } from "@xterm/xterm";
import "@xterm/xterm/css/xterm.css";
import { rowAt } from "./rows";

export type Size = { cols: number; rows: number };

export type ScrollPlace = { line: number; anchor: string };

export type ScrollRange = { visibleRows: number; totalRows: number };

export type ViewRows = { height: number; cellWidth: number; count: number; cursor: number | null };

export type TerminalPreparation = {
  size: Size;
  bind(id: string): void;
  dispose(): void;
};

type PrintedLinks = { open: (printed: Printed) => void; probe: LinkProbe | null };

export type Emulator = {
  readonly ready?: Promise<void> | undefined;
  bind?: (id: string) => void;
  prepare?(host: HTMLElement, settled?: () => boolean, signal?: AbortSignal): Promise<Size>;
  write(bytes: Uint8Array, parsed?: () => void): void;
  setSize(size: Size): void;
  setFontSize(size: number): void;
  reset(): void;
  setPictures?(pictures: Record<string, string> | null | undefined): void;
  onInput(listener: (bytes: Uint8Array, userInput?: boolean) => void): void;
  outputArrived?: ((bytes: Uint8Array) => void) | undefined;
  inputEncoding?: ((bytes: readonly number[]) => void) | undefined;
  inputEncoded?: ((bytes: readonly number[]) => void) | undefined;
  onLink(listener: (printed: Printed) => void, probe?: LinkProbe): void;
  serialize?(): Size & { data: string };
  selection(): string;
  turns(): TurnRows[];
  playLines?(printed: readonly string[]): PlayLine[];
  onFrame?(listener: () => void): void;
  selectTurn(index: number, extend: boolean): void;
  paste(text: string): void;
  show(host: HTMLElement, focus?: boolean, crop?: Size): Size;
  park?(): void;
  focus(): void;
  blur?(): void;
  isFocused?(): boolean;
  onFocusChange?(listener: (focused: boolean) => void): void;
  fit(): Size;
  isFitted?(): boolean;
  setRestoring?(restoring: boolean): void;
  redraw?(): void;
  onResize?: ((listener: (size: Size) => void) => void) | undefined;
  isAtBottom(): boolean;
  scrollPlace?(): ScrollPlace | null;
  scrollRange?(): ScrollRange;
  restoreScroll?(place: ScrollPlace): void;
  readonly parsesOffThread?: boolean | undefined;
  onScroll(listener: () => void): void;
  onRows?(listener: (rows: ViewRows) => void): void;
  scrollToBottom(): void;
  dispose(): void;
};

type InputOrigin = Terminal & { _core: { coreService: {
  onUserInput(listener: () => void): { dispose(): void };
}; mouseStateService: { isPixelEncoding: boolean } } };

const CORE_CELL = { width: 10, height: 20 };

const SGR_PREFIX = "\x1b[<";

const SGR_FIELDS = /^(\d+);(\d+);(\d+)([Mm])$/;

const inCoreCells = (data: string, cell: { width: number; height: number }): string => {
  const report = data.startsWith(SGR_PREFIX) ? SGR_FIELDS.exec(data.slice(SGR_PREFIX.length)) : null;

  if (!report || cell.width === 0 || cell.height === 0) return data;

  const [, button, x, y, final] = report;

  return `${SGR_PREFIX}${button};${Math.floor(Number(x) / cell.width * CORE_CELL.width)};${Math.floor(Number(y) / cell.height * CORE_CELL.height)}${final}`;
};

const onProgramData = (terminal: Terminal, listener: (data: string) => void) => terminal.onData((data) => {
  // SAFETY: pinned xterm 6.1 keeps its `DECSET 1016` state on `_core.mouseStateService` and its measured cell on `_core._renderService.dimensions`.
  const core = (terminal as InputOrigin & RenderRows)._core;

  listener(core.mouseStateService.isPixelEncoding ? inCoreCells(data, core._renderService?.dimensions.css.cell ?? { width: 0, height: 0 }) : data);
});

type RenderRows = Terminal & { _core: { _renderService?: { _isPaused: boolean; _pausedResizeTask?: { flush(): void }; onRender?: (listener: () => void) => { dispose(): void }; dimensions: { css: { cell: { width: number; height: number } } }; refreshRows(start: number, end: number, sync: boolean): void } } };

type ViewportSync = Terminal & { _core: {
  _bufferService: { scrollLines(disp: number, suppressScrollEvent?: boolean): void };
  _viewport?: {
    _latestYDisp: number | undefined;
    _scrollableElement: { getScrollDimensions(): { height: number; scrollHeight: number; scrollTop: number } };
    _sync(): void;
  };
} };

const syncViewport = (terminal: Terminal, resetPosition = false): void => {
  // SAFETY: pinned xterm 6.1 holds `_core._viewport` once opened; its public API has no hook to re-measure scroll dimensions after `setRenderer` or un-pause.
  const viewport = (terminal as ViewportSync)._core._viewport;
  const dims = terminal.dimensions;

  if (!viewport || !dims || dims.css.canvas.height <= 0 || dims.css.cell.height <= 0) return;

  const current = viewport._scrollableElement.getScrollDimensions();
  const height = Math.trunc(dims.css.canvas.height);
  const scrollHeight = Math.trunc(dims.css.cell.height * terminal.buffer.active.length);
  const expectedTop = Math.trunc(terminal.buffer.active.viewportY * dims.css.cell.height);

  if (current.height !== height || current.scrollHeight !== scrollHeight || (resetPosition && current.scrollTop !== expectedTop)) {
    viewport._latestYDisp = undefined;
    viewport._sync();
  }
};

const resolveScrollLine = (terminal: Terminal, place: ScrollPlace): number => {
  const buffer = terminal.buffer.active;
  const clamped = Math.max(0, Math.min(place.line, buffer.baseY));

  if (place.anchor === "" || rowAt(buffer, clamped)?.translateToString(true) === place.anchor) return clamped;

  let best = -1;
  let distance = Infinity;

  for (let line = 0; line <= buffer.baseY; line += 1) {
    if (rowAt(buffer, line)?.translateToString(true) !== place.anchor) continue;

    const delta = Math.abs(line - place.line);

    if (delta < distance) {
      best = line;
      distance = delta;
    }
  }

  return best === -1 ? 0 : best;
};

const readScrollPlace = (terminal: Terminal): ScrollPlace | null => {
  const buffer = terminal.buffer.active;

  return buffer.viewportY >= buffer.baseY ? null : { line: buffer.viewportY, anchor: rowAt(buffer, buffer.viewportY)?.translateToString(true) ?? "" };
};

const readScrollRange = (terminal: Terminal): ScrollRange => {
  // SAFETY: pinned xterm 6.1 holds the viewport's scrollable dimensions on `_core._viewport._scrollableElement`.
  const viewport = (terminal as ViewportSync)._core._viewport;
  const cellHeight = terminal.dimensions?.css.cell.height ?? 0;

  if (!viewport || cellHeight <= 0) return { visibleRows: 0, totalRows: 0 };

  const dims = viewport._scrollableElement.getScrollDimensions();

  return { visibleRows: Math.round(dims.height / cellHeight), totalRows: Math.round(dims.scrollHeight / cellHeight) };
};

const applyScrollRestore = (terminal: Terminal, place: ScrollPlace, setRestoring: (active: boolean) => void): void => {
  if (terminal.buffer.active.baseY <= 0) return;

  const target = resolveScrollLine(terminal, place);

  setRestoring(true);

  try {
    syncViewport(terminal, true);
    terminal.scrollToLine(target);

    if (terminal.buffer.active.viewportY !== target) {
      // SAFETY: pinned xterm 6.1 keeps `_core._bufferService.scrollLines` to move `ydisp` and set `isUserScrolling` without pixel division.
      (terminal as ViewportSync)._core._bufferService.scrollLines(target - terminal.buffer.active.viewportY);
      terminal.refresh(0, terminal.rows - 1);
    }

    syncViewport(terminal, true);
  } finally {
    setRestoring(false);
  }
};

const ATLAS_IDLE_MS = 1000;

const watchRenderSync = (terminal: Terminal, disposers: (() => void)[]): void => {
  // SAFETY: pinned xterm 6.1 exposes `_core._renderService.onRender` once opened.
  const sub = (terminal as RenderRows)._core._renderService?.onRender?.(() => syncViewport(terminal));

  if (sub) disposers.push(() => sub.dispose());
};

const restoreMask = (terminal: Terminal, opened: () => boolean): Pick<Emulator, "setRestoring" | "reset"> => {
  let restoring = false;

  return {
    setRestoring: (active) => {
      if (restoring === active) return;

      restoring = active;

      if (opened()) terminal.write(active ? "\x1b[?2026h" : "\x1b[?2026l");
    },
    reset: () => terminal.write(restoring ? "\x1bc\x1b[?2026h" : "\x1bc"),
  };
};

const trackWheel = (terminal: Terminal) => {
  const wheel = { active: false };

  terminal.attachCustomWheelEventHandler(() => {
    wheel.active = true;
    queueMicrotask(() => { wheel.active = false; });

    return true;
  });

  return wheel;
};

const attachInput = (
  terminal: Terminal,
  disposers: (() => void)[],
  wheel: { active: boolean },
  listener: (bytes: Uint8Array, userInput?: boolean) => void,
  refit: () => boolean,
  probe: EchoProbe | undefined,
  getId: () => string,
): void => {
  // SAFETY: pinned xterm 6.0 CoreService fires onUserInput immediately before onData for keys, IME and paste.
  const core = (terminal as InputOrigin)._core.coreService;
  let userInput = false;
  const input = core.onUserInput(() => { userInput = true; });

  disposers.push(() => input.dispose());
  onProgramData(terminal, (text) => {
    const accepted = userInput && !wheel.active;

    userInput = false;
    wheel.active = false;
    refit();
    const id = getId();

    probe?.input(id);
    listener(encoder.encode(probe?.frame?.(text, id) ?? text), accepted);
  });
  terminal.onBinary((text) => {
    const accepted = !wheel.active;

    wheel.active = false;
    refit();
    listener(Uint8Array.from(text, (char) => char.charCodeAt(0)), accepted);
  });
};

const drawNow = (terminal: Terminal, resume = false): void => {
  // SAFETY: pinned xterm 6.1 holds `_core._renderService` on its Terminal; the optional chain covers its absence, and its own observer then resumes as before.
  const service = (terminal as RenderRows)._core._renderService;

  if (resume && service) {
    service._isPaused = false;
    service._pausedResizeTask?.flush();
  }

  service?.refreshRows(0, terminal.rows - 1, true);
};

const hasContent = (terminal: Terminal, cell: IBufferCell): boolean => {
  const buffer = terminal.buffer.active;

  for (let row = 0; row < terminal.rows; row++) {
    const line = rowAt(buffer, row);

    if (line) for (let column = 0; column < line.length; column++) if (line.getCell(column, cell)?.getChars()) return true;
  }

  return false;
};

const createFitMemo = () => {
  const kept: unknown[] = [];
  const next: unknown[] = [];

  return {
    stale: (terminal: Terminal, dpr: number, webgl: boolean): boolean => {
      const { fontSize, fontFamily, fontWeight, lineHeight, letterSpacing } = terminal.options;

      next[0] = dpr;
      next[1] = fontSize;
      next[2] = fontFamily;
      next[3] = fontWeight;
      next[4] = lineHeight;
      next[5] = letterSpacing;
      next[6] = webgl;

      return next.some((value, at) => kept[at] !== value);
    },
    keep: (): void => {
      next.forEach((value, at) => { kept[at] = value; });
    },
  };
};

const reportRows = (terminal: Terminal, listener: (rows: ViewRows) => void): void => {
  let lastHeight = 0;
  let lastWidth = 0;
  let lastCount = -1;
  let lastCursor: number | null = null;

  terminal.onRender(() => {
    const buffer = terminal.buffer.active;
    // SAFETY: pinned xterm 6.1 keeps its measured cell on `_core._renderService.dimensions`; before the first measure the height is 0 and nothing is reported.
    const { height, width: cellWidth } = (terminal as RenderRows)._core._renderService?.dimensions.css.cell ?? { height: 0, width: 0 };
    const cursor = buffer.baseY + buffer.cursorY - buffer.viewportY;
    const rows: ViewRows = { height, cellWidth, count: terminal.rows, cursor: cursor >= 0 && cursor < terminal.rows ? cursor : null };

    if (height === 0 || (height === lastHeight && cellWidth === lastWidth && rows.count === lastCount && rows.cursor === lastCursor)) return;

    lastHeight = height;
    lastWidth = cellWidth;
    lastCount = rows.count;
    lastCursor = rows.cursor;
    listener(rows);
  });
};

export { attachRenderer, arabicRuns } from "./renderer";

export type { RendererAddon } from "./renderer";

export type EmulatorFactory = (id: string, copy?: (text: string) => Promise<void>) => Emulator;

const NON_ASCII = /[\u0080-\uffff]/;

const NO_RUNS: [number, number][] = [];

const encoder = new TextEncoder();

const NEWLINE = "\x1b\r";

const isShiftEnter = (event: KeyboardEvent): boolean =>
  event.key === "Enter" && event.shiftKey && !event.altKey && !event.ctrlKey && !event.metaKey && !event.isComposing;

const MAC_EDITING_KEYS = new Map(
  Object.entries({
    Backspace: { cmd: "\x15", alt: "\x1b\x7f" },
    ArrowLeft: { cmd: "\x01", alt: "\x1bb" },
    ArrowRight: { cmd: "\x05", alt: "\x1bf" },
  }),
);

const macEditingBytes = (event: KeyboardEvent): string | null => {
  if (event.isComposing || event.ctrlKey || event.shiftKey || event.metaKey === event.altKey) return null;

  const bytes = MAC_EDITING_KEYS.get(event.key);

  return bytes ? (event.metaKey ? bytes.cmd : bytes.alt) : null;
};

const SCROLLBACK_LINES = 10_000;

export const xtermOptions: ITerminalOptions = {
  allowProposedApi: true,
  get documentOverride() {
    return document;
  },
  fontFamily: terminalTokens.family,
  fontSize: DEFAULT_FONT_SIZE,
  fontWeight: terminalTokens.weight,
  lineHeight: terminalTokens.lineHeight,
  letterSpacing: terminalTokens.letterSpacing,
  macOptionClickForcesSelection: true,
  scrollback: SCROLLBACK_LINES,
  get theme() {
    return terminalThemeFor();
  },
};

export type EchoProbe = {
  input(id: string): void;
  frame?(text: string, id: string): string;
  encoding(id: string, bytes: readonly number[]): void;
  encoded(id: string, bytes: readonly number[]): void;
  arrived(bytes: Uint8Array, id: string): void;
  written(bytes: Uint8Array, id: string): void;
  rendered(id: string): void;
  renderer(webgl: boolean, id: string): void;
};

export const dropInlineGround = (element: HTMLElement, disposers: (() => void)[]): void => {
  const grounds = [
    element.matches(".xterm") ? element : element.querySelector<HTMLElement>(".xterm"),
    element.querySelector<HTMLElement>(".xterm-viewport"),
    element.querySelector<HTMLElement>(".xterm-scrollable-element"),
  ].filter((ground): ground is HTMLElement => ground !== null);

  for (const ground of grounds) {
    const drop = () => ground.style.removeProperty("background-color");
    const observer = new MutationObserver(drop);

    drop();
    observer.observe(ground, { attributes: true, attributeFilter: ["style"] });
    disposers.push(() => observer.disconnect());
  }
};

const WEBGL_DEFER_MS = 400, PARK_COOLDOWN_MS = 2000;

const attachWebgl = (
  terminal: Terminal,
  renderer: Renderer,
  webglDenied: boolean,
  createWebgl: () => RendererAddon,
  probe: EchoProbe | undefined,
  id: string,
) => {
  if (renderer.kind === "parked") renderer = { kind: "dom" };

  if (!webglDenied) {
    renderer = loadWebgl(terminal, createWebgl, console.warn, () => probe?.renderer(false, id));
    webglDenied = renderer.kind !== "webgl";
  }

  probe?.renderer(!webglDenied, id);

  return { renderer, webglDenied };
};

const createSwitchTracker = (cooldownMs: number) => {
  let lastId: string | null = null;
  let lastAt = -Infinity;

  return (id: string): boolean => {
    const rapid = lastId !== null && lastId !== id && Date.now() - lastAt < cooldownMs;

    lastId = id;
    lastAt = Date.now();

    return rapid;
  };
};

const createWebglLoader = (load: () => void, isRecentPark: () => boolean) => {
  const defer = debounce(load, WEBGL_DEFER_MS);

  const attach = () => {
    defer.clear();

    if (isRecentPark()) defer();
    else load();
  };

  return { attach, cancel: defer.clear };
};

const openWithoutSliderSheet = (terminal: Terminal, parent: HTMLElement): void => {
  terminal.open(parent);
  [...parent.querySelectorAll("style")].find((style) => style.textContent?.includes(".xterm-slider"))?.remove();
};

export const createXtermEmulators = (
  probe?: EchoProbe,
  createWebgl: () => RendererAddon = () => new WebglAddon(),
): EmulatorFactory => {
  let webglDenied = false;
  const isRapidSwitch = createSwitchTracker(PARK_COOLDOWN_MS);

  return (id, copy) => {
    const terminal = new Terminal({ ...xtermOptions, ...terminalType() });
    const serializer = new SerializeAddon();
    terminal.loadAddon(serializer);
    terminal.loadAddon(new ClipboardAddon(undefined, {
      readText: () => "",
      writeText: (selection, text) => selection === "c" ? copy?.(text) : undefined,
    }));
    terminal.loadAddon(new Unicode11Addon());
    terminal.unicode.activeVersion = "11";
    const element = document.createElement("div");

    element.dataset.terminal = id;

    let resized: (size: Size) => void = () => {};

    let opened = false;
    let disposed = false;
    let focusOnShow = true;
    let fontsReady = !document.fonts;

    let owner: Owner | null = null;

    const stopListeners = createRoot(dispose => {
      owner = getOwner();

      return dispose;
    });

    const within = (attach: () => void) => { runWithOwner(owner, attach); };

    const effectiveFont = () => loadEffectiveFont(terminal, () => disposed);

    const ready = document.fonts ? loadDefaultFaces().then(effectiveFont).catch((failure: Error) => {
      console.warn("Terminal font unavailable; using the fallback face", failure);
    }).then(() => {
      fontsReady = true;

      if (element.parentElement && !disposed) {
        remeasureFallback();
        size();
      }
    }) : undefined;

    let remeasureFallback = () => {};

    let fontChanged = false;
    let fontViewport: IMarker | null = null;
    let fontFrame: number | null = null;
    let restoringScroll = false;
    const wheel = trackWheel(terminal);
    let renderer: Renderer = { kind: "dom" };
    const disposers: (() => void)[] = [];
    const atlas = atlasTrimmer(terminal, () => renderer, ATLAS_IDLE_MS);

    disposers.push(atlas.dispose);
    element.style.height = "100%";
    element.style.gridArea = "1 / 1";
    const fitter = createCropFit(terminal, element);

    const flag = (name: string, on: boolean) => {
      if (element.hasAttribute(name) !== on) element.toggleAttribute(name, on);
    };

    const fit = createFitMemo();
    const rowCell = terminal.buffer.active.getNullCell();

    terminal.onRender(() => {
      syncViewport(terminal);
      const buffer = terminal.buffer.active;
      const scrollback = buffer.baseY > 0;

      flag("data-scrollback", scrollback);
      flag("data-terminal-content", scrollback || hasContent(terminal, rowCell));
      probe?.rendered(id);

      if (fit.stale(terminal, window.devicePixelRatio, renderer.kind === "webgl") && refit()) fit.keep();
    });
    terminal.onScroll(() => {
      flag("data-scrollback", terminal.buffer.active.baseY > 0);

      if (opened && !restoringScroll && terminal.buffer.active.baseY > 0) showScrollbars(element);
    });

    disposers.push(refuseDaemonReplies(terminal));

    const pictures = attachPictures(terminal);

    disposers.push(pictures.dispose);

    terminal.attachCustomKeyEventHandler((event) => {
      wheel.active = false;
      const bytes = isShiftEnter(event) ? NEWLINE : macEditingBytes(event);

      if (bytes === null) return true;

      if (event.type === "keydown") {
        event.preventDefault();
        terminal.input(bytes, true);
      }

      return false;
    });

    const links: PrintedLinks = { open: () => {}, probe: null };

    const clearOldSelection = (event: MouseEvent) => {
      if (event.button !== 0 || event.ctrlKey) return;

      if (!(event.target instanceof Element && event.target.closest(".pad-rich-editor"))) window.getSelection()?.removeAllRanges();
      terminal.clearSelection();
    };

    within(() => makeEventListener(window, "pointerdown", clearOldSelection, true));
    within(() => { onCleanup(attachLinkGestures(terminal, element, printed => links.open(printed), () => links.probe)); onCleanup(paintSelection(terminal)); });

    const shellTurns = attachTurns(terminal, (first, last) => terminal.selectLines(first, last));

    const followScheme = () => {
      terminal.options.theme = terminalThemeFor();
    };

    const contrast = window.matchMedia?.("(prefers-contrast: more)");
    const forced = window.matchMedia?.("(forced-colors: active)");

    within(() => {
      for (const query of [contrast, forced]) if (query) makeEventListener(query, "change", followScheme);

      onCleanup(followAppAppearance(followScheme));
    });

    const restoreFontViewport = () => {
      fontFrame = null;

      if (fontViewport === null || fontChanged) return;

      if (!fontViewport.isDisposed) {
        terminal.scrollLines(-terminal.buffer.active.length);
        terminal.scrollToLine(fontViewport.line);
      }

      fontViewport.dispose();
      fontViewport = null;
    };

    const size = (): Size => {
      if (!fontsReady || disposed || element.closest("[hidden]")) return { cols: terminal.cols, rows: terminal.rows };

      const previous = { cols: terminal.cols, rows: terminal.rows };
      const proposed = fitter.propose();
      const changing = proposed && (proposed.cols !== previous.cols || proposed.rows !== previous.rows);

      if (changing) prepareFontChange();

      const restoreSelection = changing ? keepSelection(terminal, previous.cols) : undefined;
      const reflowCursorLine = terminal.options.reflowCursorLine ?? false;

      if (fontChanged) terminal.options.reflowCursorLine = true;

      try {
        fitter.fit();

        const settled = fitter.propose();

        if (settled && (settled.cols !== terminal.cols || settled.rows !== terminal.rows)) fitter.fit();
      } finally {
        terminal.options.reflowCursorLine = reflowCursorLine;
        fontChanged = false;

        restoreSelection?.();
      }

      if (fontViewport !== null) {
        if (opened) fontFrame ??= requestAnimationFrame(restoreFontViewport);
        else restoreFontViewport();
      }

      const fitted = { cols: terminal.cols, rows: terminal.rows };

      if (fitted.cols !== previous.cols || fitted.rows !== previous.rows) {
        if (opened) drawNow(terminal);

        resized(fitted);
      }

      return fitted;
    };

    const refit = (): boolean => {
      if (!opened || disposed || !fontsReady || layoutMoving() || !element.parentElement || element.closest("[hidden]")) return false;

      const proposed = fitter.propose();

      if (proposed && (proposed.cols !== terminal.cols || proposed.rows !== terminal.rows)) size();

      return true;
    };

    const prepareFontChange = () => {
      if (terminal.buffer.active.viewportY !== terminal.buffer.active.baseY) {
        const buffer = terminal.buffer.active;

        fontViewport ??= terminal.registerMarker(buffer.viewportY - buffer.baseY - buffer.cursorY) ?? null;
      }

      fontChanged = true;
    };

    within(() => {
      createEffect(() => {
        const { fontSize: _size, ...type } = terminalType();

        return type;
      }, type => {
        const next = type.fontFamily;

        if ((["fontFamily", "fontWeight", "lineHeight", "letterSpacing"] as const).every(key => terminal.options[key] === type[key])) return;

        prepareFontChange();
        Object.assign(terminal.options, type);

        if (!opened) return;

        fontsReady = false;
        void effectiveFont().catch((failure: Error) => {
          console.warn("Terminal font unavailable; using the fallback face", failure);
        }).then(() => {
          if (disposed || terminal.options.fontFamily !== next) return;

          fontsReady = true;
          prepareFontChange();
          remeasure(terminal, next);
          size();
        });
      });
    });

    const rendererLoader = createWebglLoader(() => {
      if (renderer.kind !== "arabic" && !disposed) ({ renderer, webglDenied } = attachWebgl(terminal, renderer, webglDenied, createWebgl, probe, id));
    }, () => isRapidSwitch(id));

    const open = () => {
      if (!opened) {
        remeasureFallback = remeasureOnceIfFallback(terminal, prepareFontChange);
        openWithoutSliderSheet(terminal, element);
        const { element: terminalElement } = terminal;

        if (terminalElement) within(() => { attachNativeMenu(terminal, terminalElement); makeEventListener(terminalElement, "wheel", () => { wheel.active = false; }); });
        const ligatures = new LigaturesAddon();
        terminal.loadAddon(ligatures);
        disposers.push(() => ligatures.dispose());
        opened = true;
        terminal.registerCharacterJoiner(text => {
          const runs = NON_ASCII.test(text) ? arabicRuns(text) : NO_RUNS;

          if (runs.length && renderer.kind !== "arabic") {
            const drawing = renderer;

            renderer = { kind: "arabic" };
            queueMicrotask(() => {
              if (disposed || drawing.kind !== "webgl") return;

              releaseWebgl(terminal, drawing.addon);
              probe?.renderer(false, id);
            });
          }

          return runs;
        });
        const discardComposition = () => { if (terminal.textarea) terminal.textarea.value = ""; };

        if (terminal.textarea) within(() => makeEventListener(terminal.textarea!, "blur", discardComposition));
        dropInlineGround(element, disposers);
        watchRenderSync(terminal, disposers);
        rendererLoader.attach();
      }
    };

    const show = (host: HTMLElement, focus = true, crop = { cols: 0, rows: 0 }): Size => {
      host.replaceChildren(element);
      fitter.setCrop(crop);
      focusOnShow = focus;
      open();

      if (renderer.kind === "parked") rendererLoader.attach();

      const fitted = size();

      if (focusOnShow) terminal.focus();

      return fitted;
    };

    const prepare = async (host: HTMLElement, settled = () => true, signal?: AbortSignal): Promise<Size> => {
      signal?.throwIfAborted();
      host.prepend(element);
      focusOnShow = false;
      open();
      await ready;
      signal?.throwIfAborted();

      if (document.fonts) {
        await effectiveFont();

        if (!disposed) remeasureFallback();
      }

      signal?.throwIfAborted();

      return new Promise<Size>((resolve, reject) => {
        let observed = false, frame = 0;
        const observer = new ResizeObserver(() => { observed = true; });
        const timer = setInterval(() => { observed = true; cancelAnimationFrame(frame); fit(); }, 100);
        const stop = () => { observer.disconnect(); cancelAnimationFrame(frame); clearInterval(timer); signal?.removeEventListener("abort", abort); };

        const abort = () => { stop(); reject(signal?.reason ?? new Error(appCopy.terminalPreparationCancelled)); };

        const fit = () => {
          if (disposed || signal?.aborted || !host.isConnected) { abort();

 return; }

          if (observed && settled() && host.checkVisibility() && host.clientWidth > 0 && host.clientHeight > 0) {
            const fitted = size();

            if (fitted.cols > 0 && fitted.rows > 0) { stop(); resolve(fitted);

 return; }
          }

          frame = requestAnimationFrame(fit);
        };

        observer.observe(host);
        signal?.addEventListener("abort", abort, { once: true });
        frame = requestAnimationFrame(fit);
      });
    };

    return {
      prepare,
      bind: next => { id = next; element.dataset.terminal = next; },
      ready,
      write: (bytes, parsed) => { atlas.wrote(); terminal.write(bytes, () => { probe?.written(bytes, id); parsed?.(); }); },
      setSize: ({ cols, rows }) => {
        if (opened && (terminal.cols !== cols || terminal.rows !== rows)) renderer = leaveWebgl(terminal, renderer, "dom");

        terminal.resize(cols, rows);

        if (opened && renderer.kind === "dom") rendererLoader.attach();

        if (opened) { terminal.refresh(0, terminal.rows - 1); syncViewport(terminal); }
      },
      setFontSize: (size) => {
        if (terminal.options.fontSize === size) return;

        prepareFontChange();

        terminal.options.fontSize = size;
      },
      park: () => {
        rendererLoader.cancel();

        if (opened) renderer = leaveWebgl(terminal, renderer, "parked");
      },
      ...restoreMask(terminal, () => opened),
      setPictures: pictures.setKnown,
      outputArrived: probe ? (bytes) => probe.arrived(bytes, id) : undefined,
      inputEncoding: probe ? (bytes) => probe.encoding(id, bytes) : undefined,
      inputEncoded: probe ? (bytes) => probe.encoded(id, bytes) : undefined,
      onInput: (listener) => attachInput(terminal, disposers, wheel, listener, refit, probe, () => id),
      onLink: (listener, probe) => { links.open = listener; links.probe = probe ?? null; },
      serialize: () => ({ cols: terminal.cols, rows: terminal.rows, data: serializer.serialize({ scrollback: SCROLLBACK_LINES }) }),
      selection: () => terminal.getSelection(),
      turns: shellTurns.turns, playLines: (printed) => playLines(terminal, printed), onFrame: (listener) => { terminal.onRender(() => listener()); },
      selectTurn: shellTurns.selectTurn,
      paste: (text) => terminal.paste(text),
      show,
      fit: size,
      redraw: () => { if (opened) drawNow(terminal, true); },
      onResize: (listener) => { resized = listener; },
      focus: () => terminal.focus(),
      blur: () => terminal.blur(),
      isAtBottom: () => terminal.buffer.active.viewportY === terminal.buffer.active.baseY,
      scrollPlace: () => readScrollPlace(terminal),
      scrollRange: () => readScrollRange(terminal),
      restoreScroll: (place) => applyScrollRestore(terminal, place, (active) => { restoringScroll = active; }),
      onScroll: (listener) => terminal.onScroll(() => listener()),
      onRows: (listener) => reportRows(terminal, listener),
      scrollToBottom: () => {
        fontViewport?.dispose();
        fontViewport = null;
        terminal.scrollToBottom();
      },
      dispose: () => {
        disposed = true; rendererLoader.cancel();

        if (fontFrame !== null) cancelAnimationFrame(fontFrame);

        stopListeners();
        disposers.forEach((dispose) => dispose());
        shellTurns.dispose();
        fontViewport?.dispose();
        terminal.dispose();
        element.remove();
      },
    };
  };
};
