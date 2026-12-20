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

describe("GT3 return from background skips GPU backlog replay", () => {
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
    jumpOnReturn?: boolean;
    atBottom?: boolean;
    scrollPlace?: ScrollPlace | null;
  }) => {
    const written: Uint8Array[] = [];
    let resets = 0;
    let atBottom = options.atBottom ?? true;
    let place: ScrollPlace | null = options.scrollPlace ?? null;
    let pauseNextWrite = false;
    let finishPausedWrite: (() => void) | null = null;
    let onScrollListener: (() => void) | null = null;

    const emulator: Emulator = {
      jumpOnReturn: options.jumpOnReturn,
      write: (bytes, parsed) => {
        written.push(bytes);

        if (pauseNextWrite && bytes.length > 0) {
          pauseNextWrite = false;
          finishPausedWrite = () => {
            // Simulate a parse that exhausted FRAME_PARSE_MS so drain yields to requestAnimationFrame.
            now += 10;
            parsed?.();
          };

          return;
        }

        parsed?.();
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
      resets: () => resets,
      place: () => place,
      atBottom: () => atBottom,
      pauseNextWrite: () => {
        pauseNextWrite = true;
      },
      completePausedWrite: () => {
        const done = finishPausedWrite;

        finishPausedWrite = null;
        done?.();
      },
      scrollUp: (next: ScrollPlace) => {
        place = next;
        atBottom = false;
        onScrollListener?.();
      },
    };
  };

  it("gt3_return_at_bottom_skips_backlog_replay_with_snapshot", async () => {
    const { app, connected } = await connectFakeProject([node("a")], [info("t-a")]);
    const fake = makeEmulator({ jumpOnReturn: true, atBottom: true });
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

    // Hide the app so requestAnimationFrame stops firing while output keeps arriving.
    setVisibility("hidden");
    fake.pauseNextWrite();
    app.emitOutput("t-a", "CHUNK-0-".padEnd(8192, "a"));
    app.emitOutput("t-a", "CHUNK-1-".padEnd(8192, "b"));
    app.emitOutput("t-a", "CHUNK-2-".padEnd(8192, "c"));
    app.emitOutput("t-a", "CHUNK-3-".padEnd(8192, "d"));
    fake.completePausedWrite();

    expect(pendingFrames.length).toBeGreaterThan(0);

    // Return to the app: the paused rAF resumes.
    setVisibility("visible");
    flushFrames();

    await vi.waitFor(() => expect(snapshotCount).toBe(2));
    expect(fake.resets()).toBe(1);
    expect(decoded(fake.written).filter((chunk) => chunk.startsWith("CHUNK-1-"))).toEqual([]);
    expect(decoded(fake.written).filter((chunk) => chunk.startsWith("CHUNK-2-"))).toEqual([]);
    expect(decoded(fake.written).filter((chunk) => chunk.startsWith("CHUNK-3-"))).toEqual([]);
    expect(decoded(fake.written)).toContain("FINAL+SCROLLBACK");

    // Live output arriving after the snapshot still flows normally.
    app.emitOutput("t-a", "LIVE-TAIL");
    await vi.waitFor(() => expect(decoded(fake.written)).toContain("LIVE-TAIL"));
    screens.dispose();
  });

  it("gt3_return_while_scrolled_up_keeps_scroll_place", async () => {
    const { app, connected } = await connectFakeProject([node("a")], [info("t-a")]);
    const savedPlace: ScrollPlace = { line: 5, anchor: "line-5" };

    const fake = makeEmulator({
      jumpOnReturn: true,
      atBottom: false,
      scrollPlace: savedPlace,
    });

    const screens = createRoot(() => createScreens(connected, () => fake.emulator));
    let snapshotCount = 0;

    app.handlers["terminal.snapshot"] = () => {
      snapshotCount += 1;

      return snapshotOf("INIT", 0);
    };

    screens.show("t-a", document.body.appendChild(document.createElement("div")));
    await subscribed(app, "t-a");
    await vi.waitFor(() => expect(snapshotCount).toBe(1));
    await vi.waitFor(() => expect(decoded(fake.written)).toContain("INIT"));
    fake.scrollUp(savedPlace);

    setVisibility("hidden");
    fake.pauseNextWrite();
    app.emitOutput("t-a", "CHUNK-0-".padEnd(8192, "a"));
    app.emitOutput("t-a", "CHUNK-1-".padEnd(8192, "b"));
    app.emitOutput("t-a", "CHUNK-2-".padEnd(8192, "c"));
    fake.completePausedWrite();

    setVisibility("visible");
    flushFrames();
    await vi.waitFor(() => expect(decoded(fake.written).join("")).toContain("CHUNK-2-"));

    expect(snapshotCount).toBe(1);
    expect(fake.resets()).toBe(0);
    expect(fake.atBottom()).toBe(false);
    expect(fake.place()).toEqual(savedPlace);
    expect(screens.isAtBottom("t-a")).toBe(false);
    screens.dispose();
  });

  it("gt3_xterm_path_keeps_chunked_drain_on_return", async () => {
    const { app, connected } = await connectFakeProject([node("a")], [info("t-a")]);
    const fake = makeEmulator({ jumpOnReturn: false, atBottom: true });
    const screens = createRoot(() => createScreens(connected, () => fake.emulator));
    let snapshotCount = 0;

    app.handlers["terminal.snapshot"] = () => {
      snapshotCount += 1;

      return snapshotOf("INIT", 0);
    };

    screens.show("t-a", document.body.appendChild(document.createElement("div")));
    await subscribed(app, "t-a");
    await vi.waitFor(() => expect(snapshotCount).toBe(1));
    await vi.waitFor(() => expect(decoded(fake.written)).toContain("INIT"));

    setVisibility("hidden");
    fake.pauseNextWrite();
    app.emitOutput("t-a", "CHUNK-0-".padEnd(8192, "a"));
    app.emitOutput("t-a", "CHUNK-1-".padEnd(8192, "b"));
    fake.completePausedWrite();

    setVisibility("visible");
    flushFrames();
    await vi.waitFor(() => expect(decoded(fake.written).some((c) => c.startsWith("CHUNK-1-"))).toBe(true));

    expect(snapshotCount).toBe(1);
    expect(fake.resets()).toBe(0);
    screens.dispose();
  });
});
