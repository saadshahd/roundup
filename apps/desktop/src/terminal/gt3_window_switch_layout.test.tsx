import { clearMocks, mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import type { InvokeArgs } from "@tauri-apps/api/core";
import { waitFor } from "@solidjs/testing-library";
import { flush } from "solid-js";
import { afterEach, describe, expect, it, vi } from "vitest";
import { setResizeDragging } from "../resize/dragging";
import { createNativeGpuEmulators } from "./nativeEmulator";
import { afterPaint } from "./nativeSurfaceGeometry";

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

const RECT = { x: 40, y: 38, width: 900, height: 600 };

const mountActive = async (
  proposal: () => { cols: number; rows: number },
  name: string,
) => {
  const ipc = setupMockIpc(proposal);
  const emulator = createNativeGpuEmulators(undefined, `/${name}`)("active");
  const host = document.createElement("div");

  host.className = "pane-screen";
  document.body.append(host);
  mockRect(host, RECT);
  await emulator.ready;
  emulator.show(host, false);
  await settle();

  return {
    ipc,
    emulator,
    host,
    rects: () => ipc.setRects().filter(call => call.terminalId.includes("active")),
    cleanup: async () => {
      emulator.dispose();
      await settle();
      host.remove();
    },
  };
};

describe("GT3b window wake and viewport change re-send the surface rect", () => {
  it.each([
    ["focus", () => window.dispatchEvent(new Event("focus"))],
    ["pageshow", () => window.dispatchEvent(new Event("pageshow"))],
    ["visibility", () => {
      Object.defineProperty(document, "visibilityState", { configurable: true, value: "visible" });
      document.dispatchEvent(new Event("visibilitychange"));
    }],
  ])("gt3b_%s_sends_set_rect_once", async (_name, fire) => {
    const t = await mountActive(() => ({ cols: 80, rows: 24 }), `wake-${_name}`);
    const before = t.rects().length;

    fire();
    await settle(60);

    const added = t.rects().slice(before);

    expect(added).toHaveLength(1);
    expect(added[0]).toMatchObject({ rect: RECT, visible: true });
    await t.cleanup();
  });

  it("gt3b_dpr_change_sends_set_rect_once", async () => {
    const listeners = new Map<string, Set<() => void>>();

    Object.defineProperty(window, "devicePixelRatio", { configurable: true, value: 2 });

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
      const t = await mountActive(() => ({ cols: 90, rows: 28 }), "dpr");
      const before = t.rects().length;

      Object.defineProperty(window, "devicePixelRatio", { configurable: true, value: 1 });

      for (const cb of Array.from(listeners.get("(resolution:2dppx)") ?? [])) cb();
      await settle(60);

      const added = t.rects().slice(before);

      expect(added).toHaveLength(1);
      expect(added[0]).toMatchObject({ rect: RECT, dpr: 1, visible: true });
      await t.cleanup();
    } finally {
      window.matchMedia = origMatchMedia;
    }
  });

  it("gt3b_viewport_height_change_sends_set_rect_once", async () => {
    Object.defineProperty(window, "innerHeight", { configurable: true, value: 800 });

    const t = await mountActive(() => ({ cols: 90, rows: 28 }), "viewport");
    const before = t.rects().length;

    Object.defineProperty(window, "innerHeight", { configurable: true, value: 960 });
    window.dispatchEvent(new Event("resize"));
    await nextFrame();
    await settle(60);

    const added = t.rects().slice(before);

    expect(added).toHaveLength(1);
    expect(added[0]).toMatchObject({ rect: RECT, visible: true });
    await t.cleanup();
  });

  it("gt3b_parked_surface_sends_nothing_on_wake", async () => {
    const ipc = setupMockIpc(() => ({ cols: 80, rows: 24 }));
    const parked = createNativeGpuEmulators(undefined, "/parked-wake")("parked");
    const host = document.createElement("div");

    host.className = "pane-screen";
    document.body.append(host);
    mockRect(host, RECT);
    await parked.ready;
    parked.show(host, false);
    await settle();
    parked.park?.();
    await afterPaint();
    await settle();

    const before = ipc.setRects().length;

    window.dispatchEvent(new Event("focus"));
    window.dispatchEvent(new Event("pageshow"));
    document.dispatchEvent(new Event("visibilitychange"));
    await settle(60);

    expect(ipc.setRects()).toHaveLength(before);
    parked.dispose();
    await settle();
    host.remove();
  });

  it("gt3b_font_change_drops_stale_proposal", async () => {
    let fitted = { cols: 100, rows: 30 };
    const t = await mountActive(() => fitted, "font");

    await waitFor(() => expect(t.ipc.resizes().at(-1)).toMatchObject({ cols: 100, rows: 30 }));

    fitted = { cols: 92, rows: 24 };
    t.emulator.setFontSize(16);

    expect(t.emulator.fit()).toEqual({ cols: 100, rows: 30 });
    await waitFor(() => expect(t.ipc.resizes().at(-1)).toMatchObject({ cols: 92, rows: 24 }));
    await t.cleanup();
  });

  it("gt3b_layout_settle_commits_matching_proposal", async () => {
    let fitted = { cols: 100, rows: 30 };
    const ipc = setupMockIpc(() => fitted);
    const host = document.createElement("div");

    host.className = "pane-screen";
    document.body.append(host);
    let rect = RECT;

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

    rect = { ...RECT, width: 1100 };
    fitted = { cols: 124, rows: 30 };
    await nextFrame();
    await settle();

    expect(ipc.resizes().at(-1)).toMatchObject({ cols: 100, rows: 30 });

    setResizeDragging(false);
    flush();
    await waitFor(() => expect(ipc.resizes().at(-1)).toMatchObject({ cols: 124, rows: 30 }));

    emulator.dispose();
    await settle();
    host.remove();
  });
});
