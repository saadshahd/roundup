import * as xtermModule from "@xterm/xterm";
import type { IBuffer, IBufferCell, Terminal } from "@xterm/xterm";
import { FitAddon } from "@xterm/addon-fit";
import { createRoot, flush } from "solid-js";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { info, node } from "../testing/nodes";
import { fromBase64, toBase64 } from "./base64";
import { createXtermEmulators } from "./emulator";
import type { RendererAddon, Size } from "./emulator";
import { connectFakeProject, subscribed } from "./paneHarness";
import { createScreens, HIDDEN_RELEASE_MS } from "./screens";
import type { Screens } from "./screens";
import type { FakeApp } from "../testing/fakeApp";

const TERMINAL_ID = "t-a";

const FINAL_SIZE: Size = { cols: 60, rows: 12 };

const CELL = { width: 8, height: 16 };

type RenderDimensions = {
  css: { canvas: { width: number; height: number }; cell: { width: number; height: number } };
  device: { canvas: { width: number; height: number }; cell: { width: number; height: number }; char: { width: number; height: number; left: number; top: number } };
};

type RedrawEvent = { start: number; end: number; sync?: boolean };

type XtermRenderer = {
  dimensions: RenderDimensions;
  onRequestRedraw(cb: (event: RedrawEvent) => void): { dispose(): void };
  dispose(): void;
  clear(): void;
  handleDevicePixelRatioChange(): void;
  handleCharSizeChanged(): void;
  handleBlur(): void;
  handleFocus(): void;
  handleSelectionChanged(): void;
  handleCursorMove(): void;
  handleResize(): void;
  renderRows(): void;
};

type XtermCore = Terminal & {
  _core: {
    _store: { _isDisposed: boolean };
    _renderService: {
      _renderer: { value: XtermRenderer | undefined };
      setRenderer(renderer: XtermRenderer): void;
      handleResize(cols: number, rows: number): void;
      dimensions: RenderDimensions;
    };
    _createRenderer(): XtermRenderer;
  };
};

type FitAddonWithTerminal = FitAddon & { _terminal?: Terminal };

type ObserverRecord = {
  target: Element;
  notify: (isIntersecting: boolean) => void;
};

let observers: ObserverRecord[] = [];

let pendingFrames: FrameRequestCallback[] = [];

let framesPaused = false;

let frameSeq = 0;

let fitSizes = new WeakMap<Terminal, Size>();

let fitSpied = false;

const flushFrames = (count = 2): void => {
  for (let step = 0; step < count; step += 1) {
    const batch = pendingFrames.splice(0);

    for (const callback of batch) callback(performance.now());
  }
};

const historyChunk = (count: number, start = 0): string =>
  Array.from({ length: count }, (_, index) => {
    const line = start + index;
    const style = index % 3 === 0 ? "\x1b[31;1m" : index % 3 === 1 ? "\x1b[38;5;208;3m" : "\x1b[48;2;10;20;30;4m";

    return `${style}row-${String(line).padStart(4, "0")}\x1b[0m\r\n`;
  }).join("");

const altScreenCycle = (): string =>
  "\x1b[?1000h\x1b[?2004h\x1b[?1h\x1b[?25l"
  + "\x1b[?1049h\x1b[2J\x1b[H\x1b[36;1malt-screen-line-1\x1b[0m\r\nalt-screen-line-2"
  + "\x1b[?1049l"
  + "\x1b[32mafter-alt\x1b[0m\r\n";

const fullStream = () => ({
  head: historyChunk(40, 0),
  tail: `${historyChunk(8, 40)}${altScreenCycle()}`,
});

const serializeCell = (cell: IBufferCell): string => [
  cell.getChars(),
  cell.getFgColorMode(),
  cell.getFgColor(),
  cell.getBgColorMode(),
  cell.getBgColor(),
  cell.isBold(),
  cell.isItalic(),
  cell.isUnderline(),
  cell.isDim(),
  cell.isInverse(),
  cell.isInvisible(),
  cell.isStrikethrough(),
].join(":");

const readBufferRows = (buffer: IBuffer, cols: number, fromBottom: number): string[][] => {
  const start = Math.max(0, buffer.length - fromBottom);
  const rows: string[][] = [];
  const scratch = buffer.getNullCell();

  for (let row = start; row < buffer.length; row += 1) {
    const line = buffer.getLine(row);
    const cells: string[] = [];

    for (let col = 0; col < cols; col += 1) {
      const cell = line?.getCell(col, scratch);

      cells.push(cell ? serializeCell(cell) : "");
    }

    rows.push(cells);
  }

  return rows;
};

const readModes = (terminal: Terminal) => ({
  mouseTrackingMode: terminal.modes.mouseTrackingMode,
  bracketedPasteMode: terminal.modes.bracketedPasteMode,
  applicationCursorKeysMode: terminal.modes.applicationCursorKeysMode,
  showCursor: terminal.modes.showCursor,
});

const readScrollRange = (harness: Harness) =>
  harness.screens.emulatorFor(TERMINAL_ID).scrollRange?.() ?? { visibleRows: 0, totalRows: 0 };

const wheelUp = (terminal: Terminal): void => {
  const target = terminal.element;

  if (!target) throw new Error("terminal is not opened");

  target.dispatchEvent(new WheelEvent("wheel", {
    deltaY: -100,
    deltaMode: WheelEvent.DOM_DELTA_PIXEL,
    bubbles: true,
    cancelable: true,
  }));
};

const writtenBytes = (app: FakeApp): string[] =>
  app.calls
    .filter((call): call is { method: "terminal.write"; params: { id: string; data: string } } => call.method === "terminal.write")
    .map(call => new TextDecoder().decode(fromBase64(call.params.data)));

/** Renderer addon that swaps xterm's renderer through `setRenderer`, then reports measured canvas layout via `onRequestRedraw` just like `WebglRenderer`. */
const makeSwappingWebgl = () => {
  let applyLayout = () => {};

  const createWebgl = (): RendererAddon => {
    let hostTerminal: XtermCore | null = null;
    let listener = () => {};

    return {
      activate(terminal: Terminal) {
        // SAFETY: xterm 6.1 exposes `_core._renderService` to renderer addons just as `@xterm/addon-webgl` uses it.
        const coreTerminal = terminal as XtermCore;
        const core = coreTerminal._core;

        hostTerminal = coreTerminal;

        const measured = (): RenderDimensions => ({
          css: {
            canvas: { width: terminal.cols * CELL.width, height: terminal.rows * CELL.height },
            cell: { width: CELL.width, height: CELL.height },
          },
          device: {
            canvas: { width: terminal.cols * CELL.width, height: terminal.rows * CELL.height },
            cell: { width: CELL.width, height: CELL.height },
            char: { width: CELL.width, height: CELL.height, left: 0, top: 0 },
          },
        });

        const stale: RenderDimensions = {
          css: {
            canvas: { width: FINAL_SIZE.cols * CELL.width, height: FINAL_SIZE.rows * CELL.height },
            cell: { width: CELL.width, height: CELL.height },
          },
          device: {
            canvas: { width: FINAL_SIZE.cols * CELL.width, height: FINAL_SIZE.rows * CELL.height },
            cell: { width: CELL.width, height: CELL.height },
            char: { width: CELL.width, height: CELL.height, left: 0, top: 0 },
          },
        };

        let redraw: (event: { start: number; end: number; sync?: boolean }) => void = () => {};

        const customRenderer = {
          dimensions: stale,
          onRequestRedraw(cb: (event: { start: number; end: number; sync?: boolean }) => void) {
            redraw = cb;

            return { dispose() { redraw = () => {}; } };
          },
          dispose() {},
          clear() {},
          handleDevicePixelRatioChange() {},
          handleCharSizeChanged() {},
          handleBlur() {},
          handleFocus() {},
          handleSelectionChanged() {},
          handleCursorMove() {},
          handleResize() {
            customRenderer.dimensions = measured();
          },
          renderRows() {},
        };

        core._renderService.setRenderer(customRenderer);
        applyLayout = () => {
          if (!hostTerminal || hostTerminal._core._store._isDisposed) return;

          customRenderer.dimensions = measured();
          redraw({ start: 0, end: terminal.rows - 1, sync: true });
        };
      },
      dispose() {
        if (!hostTerminal || hostTerminal._core._store._isDisposed) return;

        const core = hostTerminal._core;

        core._renderService.setRenderer(core._createRenderer());
        core._renderService.handleResize(hostTerminal.cols, hostTerminal.rows);
        hostTerminal = null;
      },
      onContextLoss(cb) {
        listener = cb;

        return { dispose() { void listener; } };
      },
    };
  };

  return { createWebgl, applyCanvasLayout: () => applyLayout() };
};

type Harness = {
  app: FakeApp;
  screens: Screens;
  host: HTMLElement;
  terminal: () => Terminal;
  terminals: Terminal[];
  setFitSize: (size: Size) => void;
  push: (text: string) => void;
  pushGap: (text: string) => void;
  settleWrites: () => Promise<void>;
  dispose: () => void;
};

const mountHarness = async (options?: { size?: Size; createWebgl?: () => RendererAddon; focus?: boolean }): Promise<Harness> => {
  const initialSize = options?.size ?? FINAL_SIZE;
  let fitSize = initialSize;
  const { app, connected } = await connectFakeProject([node("a")], [info(TERMINAL_ID)]);
  const logChunks: string[] = [];

  app.handlers["terminal.snapshot"] = () => ({
    ...fitSize,
    after: app.outputPositions.get(TERMINAL_ID) ?? 0,
    data: toBase64(new TextEncoder().encode(logChunks.join(""))),
  });

  const terminals: Terminal[] = [];
  const noWebgl = (): RendererAddon => { throw new Error("webgl unavailable in jsdom"); };

  const createEmulators = createXtermEmulators(undefined, options?.createWebgl ?? noWebgl);

  const screens = createRoot(() => createScreens(connected, (id, copy) => {
    const spy = vi.spyOn(xtermModule, "Terminal");
    const emulator = createEmulators(id, copy);
    // SAFETY: `createXtermEmulators` constructs exactly one `Terminal` per invocation.
    const instance = spy.mock.instances[0] as Terminal;

    spy.mockRestore();
    fitSizes.set(instance, fitSize);
    terminals.push(instance);

    return emulator;
  }));

  const host = document.body.appendChild(document.createElement("div"));

  if (!fitSpied) {
    fitSpied = true;
    vi.spyOn(FitAddon.prototype, "proposeDimensions").mockImplementation(function (this: FitAddon) {
      // SAFETY: `@xterm/addon-fit` stores its attached terminal on `_terminal`.
      const owner = (this as FitAddonWithTerminal)._terminal;

      return (owner && fitSizes.get(owner)) ?? FINAL_SIZE;
    });
    vi.spyOn(FitAddon.prototype, "fit").mockImplementation(function (this: FitAddon) {
      // SAFETY: `@xterm/addon-fit` stores its attached terminal on `_terminal`.
      const owner = (this as FitAddonWithTerminal)._terminal;
      const next = (owner && fitSizes.get(owner)) ?? FINAL_SIZE;

      if (owner) owner.resize(next.cols, next.rows);
    });
  }

  screens.show(TERMINAL_ID, host, options?.focus ?? true);
  await subscribed(app, TERMINAL_ID);
  await vi.waitFor(() => expect(app.calls.filter(call => call.method === "terminal.snapshot")).toHaveLength(1));

  const terminal = () => {
    const current = terminals.at(-1);

    if (!current) throw new Error("no terminal created");

    return current;
  };

  const settleWrites = async (): Promise<void> => {
    await new Promise<void>(resolve => terminal().write("", resolve));
    flushFrames(2);
    await new Promise<void>(resolve => terminal().write("", resolve));
    flushFrames(2);
  };

  await settleWrites();

  return {
    app,
    screens,
    host,
    terminal,
    terminals,
    setFitSize: (size: Size) => {
      fitSize = size;

      for (const instance of terminals) fitSizes.set(instance, size);
    },
    push: (text: string) => {
      logChunks.push(text);
      app.emitOutput(TERMINAL_ID, text);
    },
    pushGap: (text: string) => {
      logChunks.push(text);
      const from = app.outputPositions.get(TERMINAL_ID) ?? 0;
      const to = from + new TextEncoder().encode(text).length;

      app.outputPositions.set(TERMINAL_ID, to);
      app.emitGap(TERMINAL_ID, from, to);
    },
    settleWrites,
    dispose: () => {
      screens.dispose();
      connected.stopTerminalScheme();
      host.remove();
    },
  };
};

const expectEqualState = (
  subject: Harness,
  reference: Harness,
  options: { checkBufferAndModes: boolean; expectScrolledUp: boolean },
): void => {
  flush();
  const sub = subject.terminal();
  const ref = reference.terminal();

  expect(sub.buffer.active.viewportY).toBe(ref.buffer.active.viewportY);

  if (options.expectScrolledUp) {
    expect(subject.screens.isAtBottom(TERMINAL_ID)).toBe(false);
    expect(reference.screens.isAtBottom(TERMINAL_ID)).toBe(false);
  }

  const subRange = readScrollRange(subject);
  const refRange = readScrollRange(reference);

  expect(subRange.visibleRows).toBeGreaterThan(0);
  expect(subRange.totalRows).toBeGreaterThanOrEqual(subRange.visibleRows);
  expect(subRange).toEqual(refRange);

  const subBefore = writtenBytes(subject.app).length;
  const refBefore = writtenBytes(reference.app).length;

  wheelUp(sub);
  wheelUp(ref);
  expect(writtenBytes(subject.app).slice(subBefore)).toEqual(writtenBytes(reference.app).slice(refBefore));

  if (!options.checkBufferAndModes) return;

  const sharedRows = Math.min(sub.buffer.active.length, ref.buffer.active.length);

  expect(sharedRows).toBeGreaterThan(sub.rows);
  expect(readBufferRows(sub.buffer.active, sub.cols, sharedRows)).toEqual(readBufferRows(ref.buffer.active, ref.cols, sharedRows));

  expect(sub.buffer.active.type).toBe(ref.buffer.active.type);
  const sharedNormal = Math.min(sub.buffer.normal.length, ref.buffer.normal.length);

  expect(readBufferRows(sub.buffer.normal, sub.cols, sharedNormal)).toEqual(readBufferRows(ref.buffer.normal, ref.cols, sharedNormal));

  expect(readModes(sub)).toEqual(readModes(ref));
};

beforeEach(() => {
  observers = [];
  pendingFrames = [];
  framesPaused = false;
  frameSeq = 0;
  fitSizes = new WeakMap<Terminal, Size>();
  fitSpied = false;

  vi.stubGlobal("matchMedia", () => ({
    matches: false,
    addEventListener() {},
    removeEventListener() {},
    addListener() {},
    removeListener() {},
  }));

  // Provide deterministic 8x16 cell metrics so xterm's CharSizeService, RenderService and Viewport run with real scroll dimensions.
  vi.stubGlobal("OffscreenCanvas", class {
    getContext() {
      return {
        font: "",
        measureText: () => ({ width: CELL.width, fontBoundingBoxAscent: 12, fontBoundingBoxDescent: 4 }),
      };
    }
  });

  vi.stubGlobal("IntersectionObserver", class FakeIntersectionObserver implements IntersectionObserver {
    #callback: IntersectionObserverCallback;
    root: Element | Document | null = null;
    rootMargin = "0px";
    scrollMargin = "0px";
    thresholds: readonly number[] = [0];

    constructor(callback: IntersectionObserverCallback) {
      this.#callback = callback;
    }

    observe(target: Element) {
      const record: ObserverRecord = {
        target,
        notify: (isIntersecting: boolean) => {
          const emptyRect = new DOMRectReadOnly(0, 0, 0, 0);

          const entry: IntersectionObserverEntry = {
            boundingClientRect: emptyRect,
            intersectionRatio: isIntersecting ? 1 : 0,
            intersectionRect: emptyRect,
            isIntersecting,
            rootBounds: null,
            target,
            time: performance.now(),
          };

          this.#callback([entry], this);
        },
      };

      observers.push(record);
    }

    unobserve() {}
    disconnect() {}
    takeRecords(): IntersectionObserverEntry[] { return []; }
  });

  vi.stubGlobal("requestAnimationFrame", (callback: FrameRequestCallback) => {
    const id = ++frameSeq;

    pendingFrames.push(callback);

    if (!framesPaused) setTimeout(() => {
      if (!framesPaused) flushFrames(1);
    }, 0);

    return id;
  });
  vi.stubGlobal("cancelAnimationFrame", () => {});
});

afterEach(() => {
  vi.useRealTimers();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
  document.body.replaceChildren();
  localStorage.clear();
});

describe("U9272 Terminal delivery paths", () => {
  it("u9272a_a_gap_restore_keeps_the_scroll_place", async () => {
    const { head, tail } = fullStream();
    const reference = await mountHarness();
    const subject = await mountHarness();

    try {
      reference.push(head);
      subject.push(head);
      await reference.settleWrites();
      await subject.settleWrites();

      reference.terminal().scrollToLine(5);
      subject.terminal().scrollToLine(5);
      flushFrames(2);
      flush();
      expect(subject.terminal().buffer.active.viewportY).toBe(5);
      expect(subject.screens.isAtBottom(TERMINAL_ID)).toBe(false);

      reference.push(tail);
      subject.pushGap(tail);
      await vi.waitFor(() => expect(subject.app.calls.filter(call => call.method === "terminal.snapshot")).toHaveLength(2));
      await reference.settleWrites();
      await subject.settleWrites();

      expectEqualState(subject, reference, { checkBufferAndModes: true, expectScrolledUp: true });
    } finally {
      reference.dispose();
      subject.dispose();
    }
  });

  it("u9272b_an_overflow_restore_keeps_the_scroll_place", async () => {
    const { head, tail } = fullStream();
    const reference = await mountHarness();
    const subject = await mountHarness();

    try {
      reference.push(head);
      subject.push(head);
      await reference.settleWrites();
      await subject.settleWrites();

      reference.terminal().scrollToLine(6);
      subject.terminal().scrollToLine(6);
      flushFrames(2);
      flush();
      expect(subject.screens.isAtBottom(TERMINAL_ID)).toBe(false);

      // Build > 1 MiB of coloured lines that stay under xterm's 10,000-line scrollback cap, followed by the alt-screen cycle.
      const overflowPayload = `${Array.from({ length: 1_200 }, (_, i) => `\x1b[33mblk-${String(i).padStart(4, "0")}-${"x".repeat(900)}\x1b[0m\r\n`).join("")}${tail}`;

      expect(new TextEncoder().encode(overflowPayload).length).toBeGreaterThan(1_048_576);

      reference.push(overflowPayload);
      await reference.settleWrites();

      framesPaused = true;

      for (let offset = 0; offset < overflowPayload.length; offset += 262_144) {
        subject.push(overflowPayload.slice(offset, offset + 262_144));
      }

      // Let xterm finish parsing the first chunk so the pump waits on the stopped animation frame.
      await new Promise<void>(resolve => subject.terminal().write("", resolve));

      framesPaused = false;
      flushFrames(3);
      await vi.waitFor(() => expect(subject.app.calls.filter(call => call.method === "terminal.snapshot")).toHaveLength(2));
      await subject.settleWrites();

      expectEqualState(subject, reference, { checkBufferAndModes: true, expectScrolledUp: true });
    } finally {
      reference.dispose();
      subject.dispose();
    }
  });

  it("u9272c_a_released_terminal_shows_at_the_same_scroll_place", async () => {
    const { head, tail } = fullStream();
    const reference = await mountHarness();
    const subject = await mountHarness();

    try {
      const stream = `${head}${tail}`;

      reference.push(stream);
      subject.push(stream);
      await reference.settleWrites();
      await subject.settleWrites();

      reference.terminal().scrollToLine(7);
      subject.terminal().scrollToLine(7);
      flushFrames(2);
      flush();
      expect(subject.screens.isAtBottom(TERMINAL_ID)).toBe(false);

      vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
      subject.screens.hide(TERMINAL_ID);
      vi.advanceTimersByTime(HIDDEN_RELEASE_MS);
      vi.useRealTimers();

      subject.screens.show(TERMINAL_ID, subject.host);
      await subscribed(subject.app, TERMINAL_ID);
      await vi.waitFor(() => expect(subject.app.calls.filter(call => call.method === "terminal.snapshot")).toHaveLength(2));
      expect(subject.terminals).toHaveLength(2);
      await subject.settleWrites();

      expectEqualState(subject, reference, { checkBufferAndModes: true, expectScrolledUp: true });
    } finally {
      reference.dispose();
      subject.dispose();
    }
  });

  it("u9272d_a_resize_leaves_the_scrollbar_range_of_a_live_terminal", async () => {
    const { head, tail } = fullStream();
    const stream = `${head}${tail}`;
    const targetSize: Size = { cols: 72, rows: 16 };
    const webgl = makeSwappingWebgl();
    const reference = await mountHarness({ size: targetSize });
    const subject = await mountHarness({ size: FINAL_SIZE, createWebgl: webgl.createWebgl });

    try {
      webgl.applyCanvasLayout();
      reference.push(stream);
      subject.push(stream);
      await reference.settleWrites();
      await subject.settleWrites();

      // Swap the renderer via setSize, flush the resize's queued viewport sync, then deliver canvas layout and run one frame.
      subject.setFitSize(targetSize);
      subject.screens.emulatorFor(TERMINAL_ID).setSize(targetSize);
      flushFrames(1);
      webgl.applyCanvasLayout();
      flushFrames(1);

      // The scrollbar range must already hold after one frame, before any scroll corrects a stale viewport.
      expect(readScrollRange(subject)).toEqual(readScrollRange(reference));

      reference.terminal().scrollToLine(5);
      subject.terminal().scrollToLine(5);
      flushFrames(1);

      expectEqualState(subject, reference, { checkBufferAndModes: false, expectScrolledUp: true });
    } finally {
      reference.dispose();
      subject.dispose();
    }
  });

  it("u9272e_a_resize_while_off_screen_leaves_the_scrollbar_range", async () => {
    const { head, tail } = fullStream();
    const stream = `${head}${tail}`;
    const targetSize: Size = { cols: 72, rows: 16 };
    const reference = await mountHarness({ size: targetSize });
    const subject = await mountHarness({ size: FINAL_SIZE });

    try {
      reference.push(stream);
      subject.push(stream);
      await reference.settleWrites();
      await subject.settleWrites();

      const subjectObserver = observers.findLast(entry => subject.host.contains(entry.target));

      if (!subjectObserver) throw new Error("xterm did not register an IntersectionObserver on subject");

      // Pause xterm's RenderService as an off-screen screen, apply setSize, flush while paused, then intersect and run one frame.
      subject.setFitSize(targetSize);
      subjectObserver.notify(false);
      subject.screens.emulatorFor(TERMINAL_ID).setSize(targetSize);
      flushFrames(2);
      subjectObserver.notify(true);
      flushFrames(1);

      // The scrollbar range must already hold after one frame, before any scroll corrects a stale viewport.
      expect(readScrollRange(subject)).toEqual(readScrollRange(reference));

      reference.terminal().scrollToLine(5);
      subject.terminal().scrollToLine(5);
      flushFrames(1);

      expectEqualState(subject, reference, { checkBufferAndModes: false, expectScrolledUp: true });
    } finally {
      reference.dispose();
      subject.dispose();
    }
  });

  it("u9272f_a_wheel_over_an_unfocused_alternate_screen_sends_its_bytes", async () => {
    const { head } = fullStream();
    const altStream = `${head}\x1b[?1h\x1b[?1049h\x1b[2J\x1b[Halt-content`;
    const reference = await mountHarness({ focus: true });
    const subject = await mountHarness({ focus: false });

    try {
      reference.push(altStream);
      subject.push(altStream);
      await reference.settleWrites();
      await subject.settleWrites();

      const refTextarea = reference.host.querySelector<HTMLElement>(".xterm-helper-textarea");

      refTextarea?.focus();
      subject.host.querySelector<HTMLElement>(".xterm-helper-textarea")?.blur();
      subject.host.dispatchEvent(new FocusEvent("focusout", { bubbles: true }));

      expect(subject.terminal().buffer.active.type).toBe("alternate");

      wheelUp(reference.terminal());
      wheelUp(subject.terminal());

      const refWrites = writtenBytes(reference.app);
      const subWrites = writtenBytes(subject.app);

      expect(refWrites.length).toBeGreaterThan(0);
      expect(subWrites).toEqual(refWrites);

      subject.terminal().input("x", true);
      expect(writtenBytes(subject.app)).toEqual(subWrites);
    } finally {
      reference.dispose();
      subject.dispose();
    }
  });
});
