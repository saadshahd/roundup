import { clearMocks, mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import type { InvokeArgs } from "@tauri-apps/api/core";
import { emit } from "@tauri-apps/api/event";
import { cleanup } from "@solidjs/testing-library";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { OpenTarget } from "../app/seam";
import { LINK_CLICK_MS } from "./linkGestures";
import type { Printed } from "./links";
import { createNativeGpuEmulators } from "./nativeEmulator";

type RecordedMouse = { action: string; clickCount: number | null };

const readMouse = (args: InvokeArgs | undefined): RecordedMouse | null => {
  if (
    !(args instanceof Object)
    || !("mouse" in args)
    || !(args.mouse instanceof Object)
    || !("action" in args.mouse)
    || !("clickCount" in args.mouse)
  ) return null;

  const { action, clickCount } = args.mouse;

  return {
    action: String(action),
    clickCount: clickCount === null ? null : Number(clickCount),
  };
};

const setupMockIpc = () => {
  const mouse: RecordedMouse[] = [];

  mockWindows("main");
  mockIPC((cmd, args) => {
    if (cmd === "plugin:gpu-terminal|gpu_terminal_mouse") {
      const recorded = readMouse(args);

      if (recorded) mouse.push(recorded);
    }

    if (cmd === "plugin:gpu-terminal|gpu_terminal_set_rect") return { cols: 60, rows: 20 };

    return null;
  }, { shouldMockEvents: true });

  return { mouseCalls: () => mouse };
};

const mockRect = (element: HTMLElement, rect: { x: number; y: number; width: number; height: number }) => {
  vi.spyOn(element, "getBoundingClientRect").mockReturnValue({
    ...rect,
    top: rect.y,
    left: rect.x,
    right: rect.x + rect.width,
    bottom: rect.y + rect.height,
    toJSON: () => rect,
  });
};

const settle = () => new Promise<void>(resolve => setTimeout(resolve, 0));

const mountSurface = async (id: string) => {
  const ipc = setupMockIpc();
  const host = document.createElement("div");

  document.body.append(host);
  mockRect(host, { x: 0, y: 0, width: 600, height: 400 });

  const emulator = createNativeGpuEmulators()(id);
  const links: Printed[] = [];

  await emulator.ready;
  emulator.onLink(printed => links.push(printed));
  emulator.show(host, false);
  await settle();

  const surface = host.querySelector<HTMLElement>(".gpu-terminal-surface");

  if (!surface) throw new Error("expected .gpu-terminal-surface");

  mockRect(surface, { x: 0, y: 0, width: 600, height: 400 });

  return { ipc, host, emulator, surface, links };
};

afterEach(() => {
  vi.useRealTimers();
  cleanup();
  clearMocks();
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

describe("NativeEmulator link gestures and hover", () => {
  it("u365_native_click_count_double_click_cancel_and_immediate_links", async () => {
    const { ipc, host, emulator, surface, links } = await mountSurface("t-links");

    vi.useFakeTimers();

    surface.dispatchEvent(new PointerEvent("pointerdown", { clientX: 40, clientY: 20, button: 0, detail: 0, bubbles: true }));
    surface.dispatchEvent(new PointerEvent("pointerup", { clientX: 40, clientY: 20, button: 0, detail: 0, bubbles: true }));
    await vi.advanceTimersByTimeAsync(0);

    const firstPair = ipc.mouseCalls().slice(-2);

    expect(firstPair.map(mouse => ({ action: mouse.action, clickCount: mouse.clickCount }))).toEqual([
      { action: "down", clickCount: 1 },
      { action: "up", clickCount: 1 },
    ]);

    await emit("gpu-terminal:link", { terminalId: "t-links", kind: "url", url: "https://example.com/1" });
    expect(links).toEqual([]);

    await vi.advanceTimersByTimeAsync(100);
    surface.dispatchEvent(new PointerEvent("pointerdown", { clientX: 41, clientY: 20, button: 0, detail: 0, bubbles: true }));
    surface.dispatchEvent(new PointerEvent("pointerup", { clientX: 41, clientY: 20, button: 0, detail: 0, bubbles: true }));
    await vi.advanceTimersByTimeAsync(0);

    const secondPair = ipc.mouseCalls().slice(-2);

    expect(secondPair.map(mouse => ({ action: mouse.action, clickCount: mouse.clickCount }))).toEqual([
      { action: "down", clickCount: 2 },
      { action: "up", clickCount: 2 },
    ]);

    await vi.advanceTimersByTimeAsync(LINK_CLICK_MS + 50);
    expect(links).toEqual([]);

    surface.dispatchEvent(new PointerEvent("pointerdown", { clientX: 40, clientY: 20, button: 0, detail: 0, bubbles: true }));
    surface.dispatchEvent(new PointerEvent("pointerup", { clientX: 40, clientY: 20, button: 0, detail: 0, bubbles: true }));
    await vi.advanceTimersByTimeAsync(0);
    await emit("gpu-terminal:link", { terminalId: "t-links", kind: "url", url: "https://example.com/2" });
    expect(links).toEqual([]);

    await vi.advanceTimersByTimeAsync(LINK_CLICK_MS);
    expect(links).toEqual([{ kind: "url", url: "https://example.com/2" }]);

    surface.dispatchEvent(new PointerEvent("pointerdown", { clientX: 40, clientY: 20, button: 0, detail: 0, bubbles: true }));
    surface.dispatchEvent(new PointerEvent("pointerup", { clientX: 40, clientY: 20, button: 0, detail: 0, bubbles: true }));
    await vi.advanceTimersByTimeAsync(0);
    await emit("gpu-terminal:link", { terminalId: "t-links", kind: "url", url: "roundup://agent/7" });
    expect(links.at(-1)).toEqual({ kind: "url", url: "roundup://agent/7" });

    surface.dispatchEvent(new PointerEvent("pointerdown", { clientX: 40, clientY: 20, button: 0, metaKey: true, detail: 0, bubbles: true }));
    surface.dispatchEvent(new PointerEvent("pointerup", { clientX: 40, clientY: 20, button: 0, metaKey: true, detail: 0, bubbles: true }));
    await vi.advanceTimersByTimeAsync(0);
    await emit("gpu-terminal:link", { terminalId: "t-links", kind: "url", url: "https://example.com/cmd" });
    expect(links.at(-1)).toEqual({ kind: "url", url: "https://example.com/cmd" });

    const beforeCancel = links.length;

    surface.dispatchEvent(new PointerEvent("pointerdown", { clientX: 40, clientY: 20, button: 0, detail: 0, bubbles: true }));
    surface.dispatchEvent(new PointerEvent("pointercancel", { clientX: 40, clientY: 20, button: 0, bubbles: true }));
    await vi.advanceTimersByTimeAsync(0);
    expect(ipc.mouseCalls().at(-1)?.action).toBe("cancel");
    await vi.advanceTimersByTimeAsync(LINK_CLICK_MS + 50);
    expect(links).toHaveLength(beforeCancel);

    emulator.dispose();
    await vi.advanceTimersByTimeAsync(0);
    host.remove();
  });

  it("u365f_native_hover_underline_and_clear_on_leave_blur_and_hidden", async () => {
    const { ipc, host, emulator, surface } = await mountSurface("t-hover");

    await emit("gpu-terminal:rows", { terminalId: "t-hover", height: 20, count: 20, cursor: 0, cellWidth: 10 });
    await emit("gpu-terminal:hover", {
      terminalId: "t-hover",
      segments: [
        { row: 1, startCol: 4, endCol: 14 },
        { row: 2, startCol: 0, endCol: 6 },
      ],
    });

    expect(surface.style.cursor).toBe("pointer");
    expect(surface.querySelectorAll(".target-underline")).toHaveLength(2);

    surface.dispatchEvent(new PointerEvent("pointerleave", { bubbles: false }));
    await settle();
    expect(surface.style.cursor).toBe("");
    expect(surface.querySelectorAll(".target-underline")).toHaveLength(0);
    expect(ipc.mouseCalls().at(-1)?.action).toBe("leave");

    await emit("gpu-terminal:hover", { terminalId: "t-hover", segments: [{ row: 0, startCol: 0, endCol: 8 }] });
    expect(surface.querySelectorAll(".target-underline")).toHaveLength(1);
    window.dispatchEvent(new Event("blur"));
    await settle();
    expect(surface.querySelectorAll(".target-underline")).toHaveLength(0);
    expect(ipc.mouseCalls().at(-1)?.action).toBe("leave");

    await emit("gpu-terminal:hover", { terminalId: "t-hover", segments: [{ row: 0, startCol: 0, endCol: 8 }] });
    expect(surface.querySelectorAll(".target-underline")).toHaveLength(1);
    Object.defineProperty(document, "visibilityState", { configurable: true, value: "hidden" });
    document.dispatchEvent(new Event("visibilitychange"));
    await settle();
    expect(surface.querySelectorAll(".target-underline")).toHaveLength(0);
    expect(ipc.mouseCalls().at(-1)?.action).toBe("leave");
    Object.defineProperty(document, "visibilityState", { configurable: true, value: "visible" });

    emulator.dispose();
    await settle();
    host.remove();
  });

  it("u365b_open_printed_awaits_public_suffix_list_before_bare_domain_fallback", async () => {
    vi.resetModules();
    const { RpcError } = await import("../app/seam");
    const { openPrinted } = await import("./links");
    const opened: OpenTarget[] = [];

    const openTarget = async (target: OpenTarget): Promise<void> => {
      opened.push(target);

      if (target.kind === "path") throw new RpcError(-32001, "not found");
    };

    const failure = await openPrinted(openTarget, { kind: "path", path: "example.com", line: null }, ["/tmp/work"]);

    expect(failure).toBeNull();
    expect(opened).toEqual([
      { kind: "path", path: "/tmp/work/example.com", line: null },
      { kind: "url", url: "https://example.com" },
    ]);
  });
});
