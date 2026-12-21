import { copy as appCopy } from "./copy";
import { showScrollbars } from "../scrollHover";
import { layoutMoving } from "../resize/motion";
import { makeEventListener } from "@solid-primitives/event-listener";
import { debounce } from "@solid-primitives/scheduled";
import { createRoot, createEffect, getOwner, onCleanup, runWithOwner, type Owner } from "solid-js";
import { terminalType, followAppAppearance } from "../settings/preferences";
import { DEFAULT_FONT_SIZE } from "./fontSize";
import { attachLinkGestures } from "./linkGestures";
import { terminalTokens, loadDefaultFaces, loadEffectiveFont, effectiveFontLoaded, remeasure } from "./fonts";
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
import { SearchAddon } from "@xterm/addon-search";
import { SerializeAddon } from "@xterm/addon-serialize";
import { createCropFit } from "./cropFit";
import { Unicode11Addon } from "@xterm/addon-unicode11";
import { ClipboardAddon } from "@xterm/addon-clipboard";
import { LigaturesAddon } from "@xterm/addon-ligatures";
import { WebglAddon } from "@xterm/addon-webgl";
import { Terminal } from "@xterm/xterm";
import type { IBufferCell, IMarker, ITerminalOptions } from "@xterm/xterm";
import "@xterm/xterm/css/xterm.css";

export type Size = { cols: number; rows: number };

/** U9272a–c: saved viewport place in scrollback, kept across snapshot restores and emulator release. */
export type ScrollPlace = { line: number; anchor: string };

/** U9272d–e: xterm's virtual scrollbar range in rows, from its scrollable element dimensions. */
export type ScrollRange = { visibleRows: number; totalRows: number };

/** U7211a: the view's row grid as the emulator last drew it: one row's height in CSS px, the row count, and the cursor's row in the view, or null while the view is scrolled away from it. */
export type ViewRows = { height: number; count: number; cursor: number | null };

/** An attached, fitted destination owned by one launch until it binds or is disposed. */
export type TerminalPreparation = {
  size: Size;
  bind(id: string): void;
  dispose(): void;
};

/** One Terminal's screen. It exists before it is shown: bytes written to it wait for the first `show`. */
export type Emulator = {
  /** When present, wait before sending a fitted size to the Daemon. Output can be parsed while faces load. */
  readonly ready?: Promise<void> | undefined;
  bind?: (id: string) => void;
  prepare?(host: HTMLElement, settled?: () => boolean, signal?: AbortSignal): Promise<Size>;
  write(bytes: Uint8Array, parsed?: () => void): void;
  /** Restores the Daemon's screen at its recorded size before later output is written. */
  setSize(size: Size): void;
  setFontSize(size: number): void;
  /** Clears the last complete screen before a replacement snapshot is written. */
  reset(): void;
  /** U5984d: the pictures a snapshot's screen references, picture id to file path, before the snapshot is written. */
  setPictures?(pictures: Record<string, string> | null | undefined): void;
  /** Input bytes in emission order; `userInput=false` identifies protocol replies and wheel steps that need no keyboard focus. */
  onInput(listener: (bytes: Uint8Array, userInput?: boolean) => void): void;
  /** Live output event arrival, before buffering or snapshot recovery; snapshots never call it. */
  outputArrived?: ((bytes: Uint8Array) => void) | undefined;
  /** K1's optional probe: Screens calls this when the queue releases an input batch for encoding. */
  inputEncoding?: ((bytes: readonly number[]) => void) | undefined;
  /** K1's optional probe: Screens calls this after encoding its input batch, before dispatch. */
  inputEncoded?: ((bytes: readonly number[]) => void) | undefined;
  /** U365: a plain click on a web link or path printed in the Terminal; one call per click. */
  onLink(listener: (printed: Printed) => void): void;
  /** Parsed output only, at the grid SerializeAddon requires for restoration. */
  serialize?(): Size & { data: string };
  selection(): string;
  /** Z3788a: selects the next (or, `backwards`, previous) occurrence of `query` in the retained output and scrolls to it; false when none matches. Writes nothing. */
  find?(query: string, backwards?: boolean): boolean;
  /** U514: the Turns the shell's marks drew, oldest first; none for a Terminal that prints no mark. */
  turns(): TurnRows[];
  /** U7889a: the view's lines that equal one of `printed`, the commands an Agent printed; a wrapped line is one. */
  playLines?(printed: readonly string[]): PlayLine[];
  /** U7889a: fires after each drawn frame, when what the view holds may have changed. */
  onFrame?(listener: () => void): void;
  /** U514: selects Turn `index`'s rows; with `extend`, from the Turn last selected through it. */
  selectTurn(index: number, extend: boolean): void;
  paste(text: string): void;
  /** Moves the emulator into `host` and focuses it unless restoring the Rail. Until `ready` resolves, returns the snapshot grid; afterward returns the fitted size. `crop` is the blank columns and rows the program leaves at its left and top (`cropFit.ts`). */
  show(host: HTMLElement, focus?: boolean, crop?: Size): Size;
  park?(): void;
  /** Gives the keyboard back to the emulator. */
  focus(): void;
  blur?(): void;
  isFocused?(): boolean;
  onFocusChange?(listener: (focused: boolean) => void): void;
  /** The size that fills the current host, or the snapshot grid while `ready` is pending. */
  fit(): Size;
  isFitted?(): boolean;
  setRestoring?(restoring: boolean): void;
  /** IP7168d: draws the screen now, past xterm's pause for a Terminal outside the viewport; a Pane shown again calls it so its first frame holds what arrived while it was hidden, which xterm's observer would draw a task later. */
  redraw?(): void;
  /** Reports a fit caused by loaded faces or xterm's scale/cell-metric redraw, without sending input. */
  onResize?: ((listener: (size: Size) => void) => void) | undefined;
  /** Whether the view sits at the newest line; false once the user has scrolled up. */
  isAtBottom(): boolean;
  /** U9272a–c: current scrolled-up viewport place, or null while at the newest line. */
  scrollPlace?(): ScrollPlace | null;
  /** U9272d–e: xterm's scrollbar range in rows as its viewport scrollable element holds it. */
  scrollRange?(): ScrollRange;
  /** U9272a–c: restores a previously captured scroll place after a snapshot rebuild. */
  restoreScroll?(place: ScrollPlace): void;
  readonly jumpOnReturn?: boolean | undefined;
  readonly parsesOffThread?: boolean | undefined;
  /** Fires whenever the view's scroll position changes. */
  onScroll(listener: () => void): void;
  /** U7211a: fires after a drawn frame that changed the view's row grid. */
  onRows?(listener: (rows: ViewRows) => void): void;
  scrollToBottom(): void;
  dispose(): void;
};

/** xterm 6.0's synchronous user-input provenance, absent from its public onData event. */
type InputOrigin = Terminal & { _core: { coreService: {
  onUserInput(listener: () => void): { dispose(): void };
}; mouseStateService: { isPixelEncoding: boolean } } };

/** U7029b: herdr-core's own cell size in pixels, its answer to `CSI 16 t` while no viewer has given one (a restarted core's Terminal until its viewer attaches again). */
const CORE_CELL = { width: 10, height: 20 };

const SGR_PREFIX = "\x1b[<";

const SGR_FIELDS = /^(\d+);(\d+);(\d+)([Mm])$/;

/** U7029b: an SGR mouse report in pixels of `cell` turned into pixels of the core's cell, the only non-zero size a program in a Daemon Terminal learns, so it divides back to the cell under the pointer. */
const inCoreCells = (data: string, cell: { width: number; height: number }): string => {
  const report = data.startsWith(SGR_PREFIX) ? SGR_FIELDS.exec(data.slice(SGR_PREFIX.length)) : null;

  if (!report || cell.width === 0 || cell.height === 0) return data;

  const [, button, x, y, final] = report;

  return `${SGR_PREFIX}${button};${Math.floor(Number(x) / cell.width * CORE_CELL.width)};${Math.floor(Number(y) / cell.height * CORE_CELL.height)}${final}`;
};

/** U7029b: xterm's `onData`, with a pixel mouse report (`DECSET 1016`) in the core's cell and anything else unchanged. */
const onProgramData = (terminal: Terminal, listener: (data: string) => void) => terminal.onData((data) => {
  // SAFETY: pinned xterm 6.1 keeps its `DECSET 1016` state on `_core.mouseStateService` and its measured cell on `_core._renderService.dimensions`.
  const core = (terminal as InputOrigin & RenderRows)._core;

  listener(core.mouseStateService.isPixelEncoding ? inCoreCells(data, core._renderService?.dimensions.css.cell ?? { width: 0, height: 0 }) : data);
});

/** xterm's render service: its public `refresh` waits an animation frame, its `sync` flag does not; `_isPaused` is what its IntersectionObserver sets for a Terminal outside the viewport. */
type RenderRows = Terminal & { _core: { _renderService?: { _isPaused: boolean; _pausedResizeTask?: { flush(): void }; onRender?: (listener: () => void) => { dispose(): void }; dimensions: { css: { cell: { width: number; height: number } } }; refreshRows(start: number, end: number, sync: boolean): void } } };

/** xterm 6.1's Viewport updates its scroll dimensions on buffer resize/scroll, never on `RenderService.setRenderer` or un-pause after a deferred resize. */
type ViewportSync = Terminal & { _core: {
  _bufferService: { scrollLines(disp: number, suppressScrollEvent?: boolean): void };
  _viewport?: {
    _latestYDisp: number | undefined;
    _scrollableElement: { getScrollDimensions(): { height: number; scrollHeight: number; scrollTop: number } };
    _sync(): void;
  };
} };

/** U9272d–e: reconciles xterm's scroll dimensions with the rendered canvas and buffer height when a renderer swap or off-screen un-pause left them stale. */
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

/** U9272a–c: finds the restored row closest to `place.line` that matches `place.anchor`, or row 0 if the anchor was trimmed from the top. */
const resolveScrollLine = (terminal: Terminal, place: ScrollPlace): number => {
  const buffer = terminal.buffer.active;
  const clamped = Math.max(0, Math.min(place.line, buffer.baseY));

  if (place.anchor === "" || buffer.getLine(clamped)?.translateToString(true) === place.anchor) return clamped;

  let best = -1;
  let distance = Infinity;

  for (let line = 0; line <= buffer.baseY; line += 1) {
    if (buffer.getLine(line)?.translateToString(true) !== place.anchor) continue;

    const delta = Math.abs(line - place.line);

    if (delta < distance) {
      best = line;
      distance = delta;
    }
  }

  return best === -1 ? 0 : best;
};

/** U9272a–c: reads the current scrolled-up viewport place, or null while at the bottom. */
const readScrollPlace = (terminal: Terminal): ScrollPlace | null => {
  const buffer = terminal.buffer.active;

  return buffer.viewportY >= buffer.baseY ? null : { line: buffer.viewportY, anchor: buffer.getLine(buffer.viewportY)?.translateToString(true) ?? "" };
};

/** U9272d–e: reads xterm's virtual scrollbar range in rows from its viewport scrollable element. */
const readScrollRange = (terminal: Terminal): ScrollRange => {
  // SAFETY: pinned xterm 6.1 holds the viewport's scrollable dimensions on `_core._viewport._scrollableElement`.
  const viewport = (terminal as ViewportSync)._core._viewport;
  const cellHeight = terminal.dimensions?.css.cell.height ?? 0;

  if (!viewport || cellHeight <= 0) return { visibleRows: 0, totalRows: 0 };

  const dims = viewport._scrollableElement.getScrollDimensions();

  return { visibleRows: Math.round(dims.height / cellHeight), totalRows: Math.round(dims.scrollHeight / cellHeight) };
};

/** U9272a–c: restores a saved scroll place without flashing the scrollbar, falling back to BufferService when cell height is not yet measured. */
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

/** A Terminal whose writes stopped this long ago is no replay. */
const ATLAS_IDLE_MS = 1000;

/** U9272d–e: reconciles viewport scroll dimensions on every render, including renderer-initiated redraws (`isRedrawOnly`) that public `onRender` skips. */
const watchRenderSync = (terminal: Terminal, disposers: (() => void)[]): void => {
  // SAFETY: pinned xterm 6.1 exposes `_core._renderService.onRender` once opened.
  const sub = (terminal as RenderRows)._core._renderService?.onRender?.(() => syncViewport(terminal));

  if (sub) disposers.push(() => sub.dispose());
};

/** U9272f: flags active wheel dispatch through xterm's public hook so only wheel steps pass the unfocused guard. */
const trackWheel = (terminal: Terminal) => {
  const wheel = { active: false };

  terminal.attachCustomWheelEventHandler(() => {
    wheel.active = true;
    queueMicrotask(() => { wheel.active = false; });

    return true;
  });

  return wheel;
};

/** U9272f: forwards xterm input with keyboard/wheel provenance so protocol replies and alternate-screen wheel steps need no focus. */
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

/** Draws every row now. With `resume`, past xterm's pause for a Terminal outside the viewport (IP7168d): that pause lifts from an observer task, a frame late. */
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
    const line = buffer.getLine(row);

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

/** U7211a: calls `listener` after each drawn frame that changed the view's row grid. */
const reportRows = (terminal: Terminal, listener: (rows: ViewRows) => void): void => {
  let lastHeight = 0;
  let lastCount = -1;
  let lastCursor: number | null = null;

  terminal.onRender(() => {
    const buffer = terminal.buffer.active;
    // SAFETY: pinned xterm 6.1 keeps its measured cell on `_core._renderService.dimensions`; before the first measure the height is 0 and nothing is reported.
    const height = (terminal as RenderRows)._core._renderService?.dimensions.css.cell.height ?? 0;
    const cursor = buffer.baseY + buffer.cursorY - buffer.viewportY;
    const rows: ViewRows = { height, count: terminal.rows, cursor: cursor >= 0 && cursor < terminal.rows ? cursor : null };

    if (height === 0 || (height === lastHeight && rows.count === lastCount && rows.cursor === lastCursor)) return;

    lastHeight = height;
    lastCount = rows.count;
    lastCursor = rows.cursor;
    listener(rows);
  });
};

export { attachRenderer, arabicRuns } from "./renderer";

export type { RendererAddon } from "./renderer";

/** OSC 52 copies use the originating Terminal's clipboard failure owner. */
export type EmulatorFactory = (id: string, copy?: (text: string) => Promise<void>) => Emulator;

const NON_ASCII = /[\u0080-\uffff]/;

// xterm only reads the ranges, so every ASCII line shares one empty result.
const NO_RUNS: [number, number][] = [];

const encoder = new TextEncoder();

/** U399: the bytes `⌥⏎` sends, which Claude Code reads as a new line. */
const NEWLINE = "\x1b\r";

/** U399: a bare `⇧⏎` outside IME composition; every other chord keeps xterm's own encoding. */
const isShiftEnter = (event: KeyboardEvent): boolean =>
  event.key === "Enter" && event.shiftKey && !event.altKey && !event.ctrlKey && !event.metaKey && !event.isComposing;

/** U2242: the bytes Ghostty's macOS defaults send for a bare `⌘` or `⌥` with ⌫, ← or →; other chords keep xterm's encoding. */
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

/** Rule 7's 150 MB budget for ten idle Agents must hold under a Terminal that prints without end. */
const SCROLLBACK_LINES = 10_000;

export const xtermOptions: ITerminalOptions = {
  allowProposedApi: true,
  // Portal refs can still belong to an inert template; mouse listeners need the live window's document.
  get documentOverride() {
    return document;
  },
  // xterm needs resolved values rather than CSS var references.
  fontFamily: terminalTokens.family,
  fontSize: DEFAULT_FONT_SIZE,
  fontWeight: terminalTokens.weight,
  lineHeight: terminalTokens.lineHeight,
  letterSpacing: terminalTokens.letterSpacing,
  macOptionClickForcesSelection: true,
  scrollback: SCROLLBACK_LINES,
  // Read per Terminal: a module-level read is stale for every Terminal opened after the window's scheme changes.
  get theme() {
    return terminalThemeFor();
  },
};

/** What the keystroke run (`scenarios/perf.md` K1 to K3) watches: each chunk the emulator has parsed, each render, and which renderer drew. A build without the run passes none. */
export type EchoProbe = {
  /** xterm's `onData` fired: the key became bytes to send. */
  input(id: string): void;
  frame?(text: string, id: string): string;
  encoding(id: string, bytes: readonly number[]): void;
  encoded(id: string, bytes: readonly number[]): void;
  /** Live output reached the subscription, before buffering or parsing. */
  arrived(bytes: Uint8Array, id: string): void;
  written(bytes: Uint8Array, id: string): void;
  rendered(id: string): void;
  renderer(webgl: boolean, id: string): void;
};

/** xterm paints the root, viewport and scroll element backgrounds inline from the theme; the stylesheet paints them from `--terminal-background`, so each inline copy is dropped (D1) every time xterm writes it. */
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

/** The real emulators (xterm.js). WebGL is tried until the webview first refuses it, then every later Terminal goes straight to the DOM renderer. */
export const createXtermEmulators = (
  probe?: EchoProbe,
  createWebgl: () => RendererAddon = () => new WebglAddon(),
): EmulatorFactory => {
  // Shared by every emulator of this factory: the webview would retry WebGL after refusing it.
  let webglDenied = false;
  const isRapidSwitch = createSwitchTracker(PARK_COOLDOWN_MS);

  return (id, copy) => {
    const terminal = new Terminal({ ...xtermOptions, ...terminalType() });
    const serializer = new SerializeAddon();
    terminal.loadAddon(serializer);
    const searcher = new SearchAddon();
    terminal.loadAddon(searcher);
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

    // Every listener and observer this emulator adds belongs to one root, a child of whoever creates the emulator.

    let owner: Owner | null = null;

    const stopListeners = createRoot(dispose => {
      owner = getOwner();

      return dispose;
    });

    const within = (attach: () => void) => { runWithOwner(owner, attach); };

    const effectiveFont = () => loadEffectiveFont(terminal, () => disposed);

    const ready = document.fonts ? loadDefaultFaces().then(effectiveFont).catch((failure: Error) => {
      // A damaged/missing local asset still leaves the existing fallback stack usable.
      console.warn("Terminal font unavailable; using the fallback face", failure);
    }).then(() => {
      fontsReady = true;

      if (element.parentElement && !disposed) {
        remeasureFallback();
        size();
      }
    }) : undefined;

    let openedOnFallback = false;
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

    // U6283a: a flag is written only when it changes, so a scroll that changes neither writes nothing.
    const flag = (name: string, on: boolean) => {
      if (element.hasAttribute(name) !== on) element.toggleAttribute(name, on);
    };

    // U6283a: only a size, font, pixel-ratio or renderer change moves the fit; a scroll or a redraw of the same cells cannot.
    const fit = createFitMemo();
    const rowCell = terminal.buffer.active.getNullCell();

    terminal.onRender(() => {
      syncViewport(terminal);
      const buffer = terminal.buffer.active;
      const scrollback = buffer.baseY > 0;

      flag("data-scrollback", scrollback);
      // With scrollback the Terminal has content; the row scan runs only while the buffer is one screen.
      flag("data-terminal-content", scrollback || hasContent(terminal, rowCell));
      probe?.rendered(id);

      if (fit.stale(terminal, window.devicePixelRatio, renderer.kind === "webgl") && refit()) fit.keep();
    });
    terminal.onScroll(() => {
      flag("data-scrollback", terminal.buffer.active.baseY > 0);

      if (opened && !restoringScroll && terminal.buffer.active.baseY > 0) showScrollbars(element);
    });

    disposers.push(refuseDaemonReplies(terminal));

    // U5984b–e: the Daemon's OSC 7503 names each picture's file; the cells the program reserved show it.
    const pictures = attachPictures(terminal);

    disposers.push(pictures.dispose);

    // xterm also asks about the keypress that follows a keydown it did not handle, so both are refused.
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

    let linkListener: (printed: Printed) => void = () => {};

    // Capture reaches Bubble resize edges even when their handlers stop propagation.
    const clearOldSelection = (event: MouseEvent) => {
      if (event.button !== 0 || event.ctrlKey) return;

      if (!(event.target instanceof Element && event.target.closest(".pad-rich-editor"))) window.getSelection()?.removeAllRanges();
      terminal.clearSelection();
    };

    within(() => makeEventListener(window, "pointerdown", clearOldSelection, true));
    within(() => { onCleanup(attachLinkGestures(terminal, element, printed => linkListener(printed))); onCleanup(paintSelection(terminal)); });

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
        // xterm's pixel offset can disagree with viewportY after a font change; reset that origin first.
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

      // Fitting changed metrics must rewrap unfinished output instead of truncating the cursor line.
      if (fontChanged) terminal.options.reflowCursorLine = true;

      try {
        fitter.fit();

        // xterm's DOM renderer derives its cell size from the column and row counts, so a fit that changed
        // them can propose one cell more; fitting again here keeps one fit to one size.
        const settled = fitter.propose();

        if (settled && (settled.cols !== terminal.cols || settled.rows !== terminal.rows)) fitter.fit();
      } finally {
        terminal.options.reflowCursorLine = reflowCursorLine;
        fontChanged = false;

        restoreSelection?.();
      }

      if (fontViewport !== null) {
        // xterm syncs viewport pixels in its render frame; scrolling before it uses the old cell height.
        if (opened) fontFrame ??= requestAnimationFrame(restoreFontViewport);
        else restoreFontViewport();
      }

      const fitted = { cols: terminal.cols, rows: terminal.rows };

      if (fitted.cols !== previous.cols || fitted.rows !== previous.rows) {
        // U6418b: the WebGL renderer clears its canvas on resize and xterm redraws a frame later; drawing the rows
        // here keeps that blank frame from being composited.
        if (opened) drawNow(terminal);

        resized(fitted);
      }

      return fitted;
    };

    // xterm redraws both renderers after DPR/cell metrics change; host observers miss equal CSS bounds.
    // During an edge drag or a Drawer or Shelf slide, Pane refits when it ends; a live-output redraw must not fit the intermediate width.
    // True when the fit was checked, false when a guard stopped it.
    const refit = (): boolean => {
      if (!opened || disposed || !fontsReady || layoutMoving() || !element.parentElement || element.closest("[hidden]")) return false;

      const proposed = fitter.propose();

      if (proposed && (proposed.cols !== terminal.cols || proposed.rows !== terminal.rows)) size();

      return true;
    };

    const prepareFontChange = () => {
      // Markers follow xterm's rewrap; a saved physical row would jump to different content.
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

    /** Cells measured at open from a face still loading are a fallback's; those from a loaded face stand. */
    const remeasureFallback = () => {
      if (!openedOnFallback) return;

      openedOnFallback = false;
      prepareFontChange();
      remeasure(terminal);
    };

    const rendererLoader = createWebglLoader(() => {
      if (renderer.kind !== "arabic" && !disposed) ({ renderer, webglDenied } = attachWebgl(terminal, renderer, webglDenied, createWebgl, probe, id));
    }, () => isRapidSwitch(id));

    const open = () => {
      if (!opened) {
        openedOnFallback = !effectiveFontLoaded(terminal);
        terminal.open(element);
        const { element: terminalElement } = terminal;

        if (terminalElement) within(() => { attachNativeMenu(terminal, terminalElement); makeEventListener(terminalElement, "wheel", () => { wheel.active = false; }); });
        const ligatures = new LigaturesAddon();
        terminal.loadAddon(ligatures);
        // Deregister while the renderer is alive: addon disposal requests a final refresh.
        disposers.push(() => ligatures.dispose());
        opened = true;
        terminal.registerCharacterJoiner(text => {
          const runs = NON_ASCII.test(text) ? arabicRuns(text) : NO_RUNS;

          if (runs.length && renderer.kind !== "arabic") {
            const drawing = renderer;

            renderer = { kind: "arabic" };
                // WebGL clips long shaped Arabic runs. Dispose outside its render stack so xterm
            // can redraw the unchanged buffer with its supported DOM renderer.
            queueMicrotask(() => {
              if (disposed || drawing.kind !== "webgl") return;

              releaseWebgl(terminal, drawing.addon);
              probe?.renderer(false, id);
            });
          }

          return runs;
        });
        // A composition belongs to this focus interval. xterm commits from the
        // textarea later; clearing its transient buffer prevents a late commit.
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
      // Share the actual host's grid cell while its current Terminal remains on top and usable.
      host.prepend(element);
      focusOnShow = false;
      open();
      await ready;
      signal?.throwIfAborted();

      // The selected face may have changed while the bundled faces were loading.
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

        // Recreate after the snapshot resize so the old renderer never reads the reflowing buffer.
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
      reset: () => terminal.write("\x1bc"),
      setPictures: pictures.setKnown,
      outputArrived: probe ? (bytes) => probe.arrived(bytes, id) : undefined,
      inputEncoding: probe ? (bytes) => probe.encoding(id, bytes) : undefined,
      inputEncoded: probe ? (bytes) => probe.encoded(id, bytes) : undefined,
      onInput: (listener) => attachInput(terminal, disposers, wheel, listener, refit, probe, () => id),
      onLink: (listener) => { linkListener = listener; },
      serialize: () => ({ cols: terminal.cols, rows: terminal.rows, data: serializer.serialize({ scrollback: SCROLLBACK_LINES }) }),
      selection: () => terminal.getSelection(),
      find: (query, backwards = false) => query !== "" && (backwards ? searcher.findPrevious(query) : searcher.findNext(query)),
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
