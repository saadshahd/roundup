import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { createRoot } from "solid-js";
import type { Snapshot } from "@contracts/terminal/Snapshot";
import { info, node } from "../testing/nodes";
import { toBase64 } from "./base64";
import type { Emulator, ScrollPlace } from "./emulator";
import { connectFakeProject, subscribed } from "./paneHarness";
import { createScreens } from "./screens";

const text = (value: string) => new TextEncoder().encode(value);

const snapshotOf = (value: string, after: number): Snapshot => ({
  cols: 80,
  rows: 24,
  after,
  data: toBase64(text(value)),
});

const decoded = (chunks: Uint8Array[]): string[] =>
  chunks.map((chunk) => new TextDecoder().decode(chunk));

describe("GT52 no visible replay on return", () => {
  let pendingFrames: FrameRequestCallback[] = [];
  let frameSeq = 0;
  let originalVisibility: PropertyDescriptor | undefined;
  let originalNow: typeof performance.now;
  let now = 0;

  const flushFrames = () => {
    const batch = pendingFrames.splice(0);

    for (const callback of batch) callback(now);
  };

  const setVisibility = (value: DocumentVisibilityState) => {
    Object.defineProperty(document, "visibilityState", {
      configurable: true,
      value,
    });
  };

  beforeEach(() => {
    pendingFrames = [];
    frameSeq = 0;
    now = 0;
    originalVisibility = Object.getOwnPropertyDescriptor(document, "visibilityState");
    originalNow = performance.now.bind(performance);
    vi.spyOn(performance, "now").mockImplementation(() => now);
    vi.stubGlobal("requestAnimationFrame", (callback: FrameRequestCallback) => {
      pendingFrames.push(callback);

      return ++frameSeq;
    });
    vi.stubGlobal("cancelAnimationFrame", () => {});
    setVisibility("visible");
  });

  afterEach(() => {
    if (originalVisibility) {
      Object.defineProperty(document, "visibilityState", originalVisibility);
    }

    vi.spyOn(performance, "now").mockImplementation(originalNow);
    vi.restoreAllMocks();
    vi.unstubAllGlobals();
  });

  const makeEmulator = (options: {
    parsesOffThread?: boolean;
    jumpOnReturn?: boolean;
    atBottom?: boolean;
    scrollPlace?: ScrollPlace | null;
  }) => {
    const written: Uint8Array[] = [];
    const paintedScreens: string[] = [];
    let restoring = false;
    let resets = 0;
    let atBottom = options.atBottom ?? true;
    let place: ScrollPlace | null = options.scrollPlace ?? null;
    let onScrollListener: (() => void) | null = null;
    let pendingWrite: (() => void) | null = null;
    let deferWrite = false;

    const emulator: Emulator = {
      parsesOffThread: options.parsesOffThread,
      jumpOnReturn: options.jumpOnReturn,
      setRestoring: (active) => {
        restoring = active;
      },
      write: (bytes, parsed) => {
        written.push(bytes);

        const finish = () => {
          if (!options.parsesOffThread) now += 10;

          if (!restoring) paintedScreens.push(new TextDecoder().decode(bytes));

          parsed?.();
        };

        if (deferWrite && bytes.length > 0) {
          deferWrite = false;
          pendingWrite = finish;

          return;
        }

        finish();
      },
      setSize: () => {},
      setFontSize: () => {},
      reset: () => {
        resets += 1;
      },
      onInput: () => {},
      onLink: () => {},
      selection: () => "",
      turns: () => [],
      selectTurn: () => {},
      paste: () => {},
      show: () => ({ cols: 80, rows: 24 }),
      focus: () => {},
      fit: () => ({ cols: 80, rows: 24 }),
      isAtBottom: () => atBottom,
      scrollPlace: () => place,
      restoreScroll: (next) => {
        place = next;
        atBottom = false;
      },
      onScroll: (listener) => {
        onScrollListener = listener;
      },
      scrollToBottom: () => {
        atBottom = true;
        place = null;
        onScrollListener?.();
      },
      dispose: () => {},
    };

    return {
      emulator,
      written,
      paintedScreens,
      resets: () => resets,
      restoring: () => restoring,
      deferNextWrite: () => {
        deferWrite = true;
      },
      completeDeferredWrite: () => {
        const done = pendingWrite;

        pendingWrite = null;
        done?.();
      },
    };
  };

  it.each([
    { label: "gpu-terminal", parsesOffThread: true, jumpOnReturn: true },
    { label: "xterm", parsesOffThread: false, jumpOnReturn: false },
  ])("gt52_app_hidden_paints_zero_intermediate_screens ($label)", async ({ parsesOffThread, jumpOnReturn }) => {
    const { app, connected } = await connectFakeProject([node("a")], [info("t-a")]);
    const fake = makeEmulator({ parsesOffThread, jumpOnReturn, atBottom: true });
    const screens = createRoot(() => createScreens(connected, () => fake.emulator));
    let snapshotCount = 0;

    app.handlers["terminal.snapshot"] = ({ id }) => {
      snapshotCount += 1;
      const pos = app.outputPositions.get(id) ?? 0;

      return snapshotCount === 1 ? snapshotOf("INIT", 0) : snapshotOf("FINAL+SCROLLBACK", pos);
    };

    screens.show("t-a", document.body.appendChild(document.createElement("div")));
    await subscribed(app, "t-a");
    await vi.waitFor(() => expect(snapshotCount).toBe(1));
    await vi.waitFor(() => expect(decoded(fake.written)).toContain("INIT"));
    fake.written.length = 0;
    fake.paintedScreens.length = 0;

    setVisibility("hidden");
    document.dispatchEvent(new Event("visibilitychange"));
    app.emitOutput("t-a", "CHUNK-0-".padEnd(8192, "a"));
    app.emitOutput("t-a", "CHUNK-1-".padEnd(8192, "b"));
    app.emitOutput("t-a", "CHUNK-2-".padEnd(8192, "c"));

    setVisibility("visible");
    document.dispatchEvent(new Event("visibilitychange"));
    flushFrames();

    await vi.waitFor(() => expect(snapshotCount).toBe(2));
    expect(fake.paintedScreens.filter((s) => s.startsWith("CHUNK-"))).toEqual([]);
    expect(decoded(fake.written)).toContain("FINAL+SCROLLBACK");
    screens.dispose();
  });

  it.each([
    { label: "gpu-terminal", parsesOffThread: true, jumpOnReturn: true },
    { label: "xterm", parsesOffThread: false, jumpOnReturn: false },
  ])("gt52_other_app_in_front_or_covered_paints_zero_intermediate_screens ($label)", async ({ parsesOffThread, jumpOnReturn }) => {
    const { app, connected } = await connectFakeProject([node("a")], [info("t-a")]);
    const fake = makeEmulator({ parsesOffThread, jumpOnReturn, atBottom: true });
    const screens = createRoot(() => createScreens(connected, () => fake.emulator));
    let snapshotCount = 0;

    app.handlers["terminal.snapshot"] = ({ id }) => {
      snapshotCount += 1;
      const pos = app.outputPositions.get(id) ?? 0;

      return snapshotCount === 1 ? snapshotOf("INIT", 0) : snapshotOf("FINAL+SCROLLBACK", pos);
    };

    screens.show("t-a", document.body.appendChild(document.createElement("div")));
    await subscribed(app, "t-a");
    await vi.waitFor(() => expect(snapshotCount).toBe(1));
    await vi.waitFor(() => expect(decoded(fake.written)).toContain("INIT"));
    fake.written.length = 0;
    fake.paintedScreens.length = 0;

    window.dispatchEvent(new Event("blur"));
    app.emitOutput("t-a", "CHUNK-0-".padEnd(8192, "a"));
    app.emitOutput("t-a", "CHUNK-1-".padEnd(8192, "b"));
    app.emitOutput("t-a", "CHUNK-2-".padEnd(8192, "c"));

    window.dispatchEvent(new Event("focus"));
    flushFrames();

    await vi.waitFor(() => expect(snapshotCount).toBe(2));
    expect(fake.paintedScreens.filter((s) => s.startsWith("CHUNK-"))).toEqual([]);
    expect(decoded(fake.written)).toContain("FINAL+SCROLLBACK");
    screens.dispose();
  });

  it.each([
    { label: "gpu-terminal", parsesOffThread: true, jumpOnReturn: true },
    { label: "xterm", parsesOffThread: false, jumpOnReturn: false },
  ])("gt52_other_terminal_or_project_return_skips_large_catchup_replay ($label)", async ({ parsesOffThread, jumpOnReturn }) => {
    const { app, connected } = await connectFakeProject([node("a")], [info("t-a")]);
    const fake = makeEmulator({ parsesOffThread, jumpOnReturn, atBottom: true });
    const screens = createRoot(() => createScreens(connected, () => fake.emulator));
    let snapshotCount = 0;

    app.handlers["terminal.snapshot"] = ({ id }) => {
      snapshotCount += 1;
      const pos = app.outputPositions.get(id) ?? 0;

      return snapshotCount === 1 ? snapshotOf("INIT", 0) : snapshotOf("FINAL+SCROLLBACK", pos);
    };

    const bigCatchUp = "CATCHUP-".padEnd(32_768, "x");

    app.handlers["terminal.catchUp"] = () => ({
      kind: "contiguous",
      id: "t-a",
      incarnation: "fixture-t-a",
      from: 0,
      after: bigCatchUp.length,
      data: toBase64(text(bigCatchUp)),
    });

    const host = document.body.appendChild(document.createElement("div"));

    screens.show("t-a", host);
    await subscribed(app, "t-a");
    await vi.waitFor(() => expect(snapshotCount).toBe(1));
    await vi.waitFor(() => expect(decoded(fake.written)).toContain("INIT"));

    screens.hide("t-a");
    fake.written.length = 0;
    fake.paintedScreens.length = 0;

    screens.show("t-a", host);
    await vi.waitFor(() => expect(snapshotCount).toBe(2));
    expect(fake.paintedScreens.filter((s) => s.startsWith("CATCHUP-"))).toEqual([]);
    expect(decoded(fake.written)).toContain("FINAL+SCROLLBACK");
    screens.dispose();
  });
});
