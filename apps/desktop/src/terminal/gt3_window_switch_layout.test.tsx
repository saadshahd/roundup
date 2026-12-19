import { clearMocks, mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import type { InvokeArgs } from "@tauri-apps/api/core";
import { waitFor } from "@solidjs/testing-library";
import { flush } from "solid-js";
import { afterEach, describe, expect, it, vi } from "vitest";
import { setResizeDragging } from "../resize/dragging";
import { createNativeGpuEmulators } from "./nativeEmulator";

type RecordedCall = { cmd: string; args: InvokeArgs | undefined };

type SetRectArgs = {
  terminalId: string;
  rect: { x: number; y: number; width: number; height: number };
  dpr: number;
  visible: boolean;
};

type ResizeArgs = {
  terminalId: string;
  cols: number;
  rows: number;
};

const setupMockIpc = (proposal: () => { cols: number; rows: number }) => {
  const calls: RecordedCall[] = [];

  mockWindows("main");
  mockIPC((cmd, args) => {
    calls.push({ cmd, args });

    if (cmd === "plugin:gpu-terminal|gpu_terminal_set_rect") return proposal();

    return null;
  }, { shouldMockEvents: true });

  return {
    setRects: () => calls.flatMap(call => {
      if (call.cmd !== "plugin:gpu-terminal|gpu_terminal_set_rect" || !call.args) return [];

      // SAFETY: `gpu_terminal_set_rect` always passes `SetRectArgs`.
      return [call.args as SetRectArgs];
    }),
    resizes: () => calls.flatMap(call => {
      if (call.cmd !== "plugin:gpu-terminal|gpu_terminal_resize" || !call.args) return [];

      // SAFETY: `gpu_terminal_resize` always passes `ResizeArgs`.
      return [call.args as ResizeArgs];
    }),
  };
};

const mockRect = (element: HTMLElement, rect: { x: number; y: number; width: number; height: number }) =>
  vi.spyOn(element, "getBoundingClientRect").mockReturnValue({
    ...rect,
    top: rect.y,
    left: rect.x,
    right: rect.x + rect.width,
    bottom: rect.y + rect.height,
    toJSON: () => rect,
  });

const settle = (ms = 20) => new Promise<void>(resolve => setTimeout(resolve, ms));

const nextFrame = () => new Promise<void>(resolve => requestAnimationFrame(() => resolve()));

afterEach(() => {
  setResizeDragging(false);
  flush();
  clearMocks();
  vi.restoreAllMocks();
});

describe("GT3 window activation, display scale, viewport, and settle layout invariants", () => {
  it("gt3_window_focus_pageshow_visibility_resync_active_and_keep_parked_hidden", async () => {
    let fitted = { cols: 80, rows: 24 };
    const ipc = setupMockIpc(() => fitted);
    const factory = createNativeGpuEmulators(undefined, "/win-wake");
    const active = factory("active");
    const parked = factory("parked");

    const hostA = document.createElement("div");
    const hostB = document.createElement("div");

    hostA.className = "pane-screen";
    hostB.className = "pane-screen";
    document.body.append(hostA, hostB);
    mockRect(hostA, { x: 40, y: 38, width: 900, height: 600 });
    mockRect(hostB, { x: 40, y: 38, width: 900, height: 600 });

    await Promise.all([active.ready, parked.ready]);
    parked.show(hostB, false);
    await settle();
    parked.park?.();
    await settle();

    active.show(hostA, false);
    await settle();

    const activeCount0 = ipc.setRects().filter(call => call.terminalId.includes("active")).length;
    const parkedCount0 = ipc.setRects().filter(call => call.terminalId.includes("parked")).length;

    fitted = { cols: 112, rows: 34 };
    window.dispatchEvent(new Event("focus"));
    await waitFor(() => expect(ipc.setRects().filter(call => call.terminalId.includes("active")).length).toBeGreaterThan(activeCount0));
    await waitFor(() => expect(ipc.resizes().at(-1)).toMatchObject({ cols: 112, rows: 34 }));

    const activeCount1 = ipc.setRects().filter(call => call.terminalId.includes("active")).length;

    window.dispatchEvent(new Event("pageshow"));
    await waitFor(() => expect(ipc.setRects().filter(call => call.terminalId.includes("active")).length).toBeGreaterThan(activeCount1));

    const activeCount2 = ipc.setRects().filter(call => call.terminalId.includes("active")).length;

    Object.defineProperty(document, "visibilityState", { configurable: true, value: "visible" });
    document.dispatchEvent(new Event("visibilitychange"));
    await waitFor(() => expect(ipc.setRects().filter(call => call.terminalId.includes("active")).length).toBeGreaterThan(activeCount2));

    expect(ipc.setRects().filter(call => call.terminalId.includes("parked"))).toHaveLength(parkedCount0);

    active.dispose();
    parked.dispose();
    await settle();
    hostA.remove();
    hostB.remove();
  });

  it("gt3_matchmedia_dpr_change_and_viewport_height_resync_without_css_rect_change", async () => {
    const ipc = setupMockIpc(() => ({ cols: 90, rows: 28 }));
    const listeners = new Map<string, Set<() => void>>();

    Object.defineProperty(window, "devicePixelRatio", { configurable: true, value: 2 });
    Object.defineProperty(window, "innerWidth", { configurable: true, value: 1200 });
    Object.defineProperty(window, "innerHeight", { configurable: true, value: 800 });

    const origMatchMedia = window.matchMedia;

    window.matchMedia = vi.fn((query: string) => ({
      media: query,
      matches: true,
      onchange: null,
      addEventListener: (_type: string, cb: EventListenerOrEventListenerObject) => {
        const fn = "handleEvent" in cb ? () => cb.handleEvent(new Event("change")) : () => cb(new Event("change"));
        const set = listeners.get(query) ?? new Set<() => void>();

        set.add(fn);
        listeners.set(query, set);
      },
      removeEventListener: (_type: string, cb: EventListenerOrEventListenerObject) => {
        void cb;
        listeners.delete(query);
      },
      addListener: () => {},
      removeListener: () => {},
      dispatchEvent: () => true,
    }));

    try {
      const host = document.createElement("div");

      host.className = "pane-screen";
      document.body.append(host);
      mockRect(host, { x: 40, y: 38, width: 800, height: 500 });

      const emulator = createNativeGpuEmulators(undefined, "/dpr-viewport")("scale-term");

      await emulator.ready;
      emulator.show(host, false);
      await settle();

      const beforeDpr = ipc.setRects().length;

      Object.defineProperty(window, "devicePixelRatio", { configurable: true, value: 1 });
      const callbacks = Array.from(listeners.get("(resolution: 2dppx)") ?? []);

      for (const cb of callbacks) cb();

      await waitFor(() => expect(ipc.setRects().length).toBeGreaterThan(beforeDpr));
      expect(ipc.setRects().at(-1)?.dpr).toBe(1);

      const beforeViewport = ipc.setRects().length;

      Object.defineProperty(window, "innerHeight", { configurable: true, value: 960 });
      window.dispatchEvent(new Event("resize"));
      await nextFrame();
      await waitFor(() => expect(ipc.setRects().length).toBeGreaterThan(beforeViewport));

      emulator.dispose();
      await settle();
      host.remove();
    } finally {
      window.matchMedia = origMatchMedia;
    }
  });

  it("gt3_font_change_clears_stale_proposal_and_layout_moving_settle_commits_fit", async () => {
    let fitted = { cols: 100, rows: 30 };
    const ipc = setupMockIpc(() => fitted);

    const host = document.createElement("div");

    host.className = "pane-screen";
    document.body.append(host);
    let rect = { x: 40, y: 38, width: 900, height: 600 };

    vi.spyOn(host, "getBoundingClientRect").mockImplementation(() => ({
      ...rect,
      top: rect.y,
      left: rect.x,
      right: rect.x + rect.width,
      bottom: rect.y + rect.height,
      toJSON: () => rect,
    }));

    const emulator = createNativeGpuEmulators(undefined, "/fit-settle")("fit-term");

    await emulator.ready;
    emulator.show(host, false);
    await waitFor(() => expect(ipc.resizes().at(-1)).toMatchObject({ cols: 100, rows: 30 }));

    setResizeDragging(true);
    flush();

    rect = { x: 40, y: 38, width: 1100, height: 600 };
    fitted = { cols: 124, rows: 30 };
    await nextFrame();
    await settle();

    expect(ipc.resizes().at(-1)).toMatchObject({ cols: 100, rows: 30 });

    setResizeDragging(false);
    flush();
    await waitFor(() => expect(ipc.resizes().at(-1)).toMatchObject({ cols: 124, rows: 30 }));

    fitted = { cols: 92, rows: 24 };
    emulator.setFontSize(16);
    const immediate = emulator.fit();

    expect(immediate).toEqual({ cols: 124, rows: 30 });
    await waitFor(() => expect(ipc.resizes().at(-1)).toMatchObject({ cols: 92, rows: 24 }));

    emulator.dispose();
    await settle();
    host.remove();
  });
});
