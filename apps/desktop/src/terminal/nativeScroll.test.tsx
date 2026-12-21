import { clearMocks, mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import type { InvokeArgs } from "@tauri-apps/api/core";
import { emit } from "@tauri-apps/api/event";
import { cleanup } from "@solidjs/testing-library";
import { afterEach, describe, expect, it, vi } from "vitest";
import { createNativeGpuEmulators } from "./nativeEmulator";
import { afterPaint } from "./nativeSurfaceGeometry";
import type { GpuMousePayload } from "./nativeProtocol";

type RecordedCall = { cmd: string; args: InvokeArgs | undefined };

const setupMockIpc = (override: (cmd: string) => Promise<void> | undefined) => {
  const calls: RecordedCall[] = [];

  mockWindows("main");
  mockIPC((cmd, args) => {
    calls.push({ cmd, args });

    const overridden = override(cmd);

    if (overridden !== undefined) return overridden;

    if (cmd === "plugin:gpu-terminal|gpu_terminal_set_rect") {
      // SAFETY: the emulator always invokes set_rect with a rect argument; the mock reads its size.
      const rect = (args as { rect: { width: number; height: number } }).rect;

      return { cols: Math.max(2, Math.floor(rect.width / 10)), rows: Math.max(1, Math.floor(rect.height / 20)) };
    }

    if (cmd === "plugin:gpu-terminal|gpu_terminal_play_lines") return [{ row: 1, span: 1, command: "just check" }];

    if (cmd === "plugin:gpu-terminal|gpu_terminal_scroll_place") return { line: 12, anchor: "cmd" };

    return null;
  }, { shouldMockEvents: true });

  return {
    calls,
    forCmd: (name: string) => calls.filter(call => call.cmd === `plugin:gpu-terminal|${name}`),
  };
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

afterEach(async () => {
  cleanup();
  await afterPaint();
  await settle();
  clearMocks();
  vi.restoreAllMocks();
});

describe("NativeEmulator sustained scroll", () => {
  it("gt19_sustained_scroll_coalesces_wheel_play_lines_and_prioritizes_hide", async () => {
    const releaseScrolls: (() => void)[] = [];
    const releasePlayLines: (() => void)[] = [];
    const releaseWrites: (() => void)[] = [];
    let gateMouse = false;
    let gatePlayLines = false;
    let gateWrite = false;

    const ipc = setupMockIpc((cmd) => {
      if (cmd === "plugin:gpu-terminal|gpu_terminal_mouse" && gateMouse) {
        return new Promise<void>(resolve => { releaseScrolls.push(resolve); });
      }

      if (cmd === "plugin:gpu-terminal|gpu_terminal_play_lines" && gatePlayLines) {
        return new Promise<void>(resolve => { releasePlayLines.push(resolve); });
      }

      if (cmd === "plugin:gpu-terminal|gpu_terminal_write" && gateWrite) {
        return new Promise<void>(resolve => { releaseWrites.push(resolve); });
      }

      return undefined;
    });

    const host = document.createElement("div");

    document.body.append(host);
    mockRect(host, { x: 0, y: 0, width: 800, height: 600 });

    const emulator = createNativeGpuEmulators()("t-scroll-burst");

    await emulator.ready;
    emulator.show(host, false);
    await settle();

    const surface = host.querySelector<HTMLElement>(".gpu-terminal-surface");

    if (!surface) throw new Error("expected .gpu-terminal-surface");

    mockRect(surface, { x: 0, y: 0, width: 800, height: 600 });

    const printed = ["just check"];

    emulator.onFrame?.(() => { emulator.playLines?.(printed); });

    gateMouse = true;
    gatePlayLines = true;

    for (let i = 0; i < 1000; i += 1) {
      surface.dispatchEvent(new WheelEvent("wheel", { clientX: 100, clientY: 100, deltaX: 0, deltaY: -6, deltaMode: 0, bubbles: true, cancelable: true }));
    }

    for (let i = 0; i < 200; i += 1) {
      await emit("gpu-terminal:frame", { terminalId: "t-scroll-burst" });
    }

    gateMouse = false;
    gatePlayLines = false;

    const releaseAll = (queue: (() => void)[]) => {
      for (const resolve of queue.splice(0)) resolve();
    };

    releaseAll(releaseScrolls);
    releaseAll(releasePlayLines);
    await settle();

    // SAFETY: `gpu_terminal_mouse` always sends `{ mouse: GpuMousePayload }`.
    const scrollPayloads = () => ipc.forCmd("gpu_terminal_mouse")
      .map(call => (call.args as { mouse: GpuMousePayload }).mouse)
      .filter(mouse => mouse.action === "scroll");

    const burstScrolls = scrollPayloads();

    expect(burstScrolls.length).toBeLessThanOrEqual(2);
    expect(burstScrolls.reduce((sum, m) => sum + (m.deltaY ?? 0), 0)).toBe(-6000);
    expect(ipc.forCmd("gpu_terminal_play_lines").length).toBeLessThanOrEqual(2);

    const beforeReversal = burstScrolls.length;

    gateMouse = true;
    surface.dispatchEvent(new WheelEvent("wheel", { clientX: 100, clientY: 100, deltaX: 0, deltaY: 10, deltaMode: 0, bubbles: true, cancelable: true }));
    surface.dispatchEvent(new WheelEvent("wheel", { clientX: 100, clientY: 100, deltaX: 0, deltaY: 12, deltaMode: 0, bubbles: true, cancelable: true }));
    surface.dispatchEvent(new WheelEvent("wheel", { clientX: 100, clientY: 100, deltaX: 0, deltaY: 12, deltaMode: 0, bubbles: true, cancelable: true }));
    surface.dispatchEvent(new WheelEvent("wheel", { clientX: 100, clientY: 100, deltaX: 0, deltaY: -18, deltaMode: 0, bubbles: true, cancelable: true }));
    surface.dispatchEvent(new WheelEvent("wheel", { clientX: 100, clientY: 100, deltaX: 0, deltaY: -18, deltaMode: 0, bubbles: true, cancelable: true }));
    gateMouse = false;
    releaseAll(releaseScrolls);
    await settle();

    expect(scrollPayloads().slice(beforeReversal).map(m => [m.deltaY, m.wheelEvents])).toEqual([[10, 1], [24, 2], [-36, 2]]);

    const beforeBottom = scrollPayloads().length;

    gateMouse = true;
    surface.dispatchEvent(new WheelEvent("wheel", { clientX: 100, clientY: 100, deltaX: 0, deltaY: -8, deltaMode: 0, bubbles: true, cancelable: true }));
    surface.dispatchEvent(new WheelEvent("wheel", { clientX: 100, clientY: 100, deltaX: 0, deltaY: -80, deltaMode: 0, bubbles: true, cancelable: true }));
    emulator.scrollToBottom();
    gateMouse = false;
    releaseAll(releaseScrolls);
    await settle();

    expect(scrollPayloads().slice(beforeBottom).map(m => m.deltaY)).toEqual([-8]);

    const beforeParkCalls = ipc.calls.length;

    gateWrite = true;
    emulator.write(new Uint8Array([65]));
    emulator.write(new Uint8Array([66]));
    surface.dispatchEvent(new WheelEvent("wheel", { clientX: 100, clientY: 100, deltaX: 0, deltaY: -40, deltaMode: 0, bubbles: true, cancelable: true }));
    await emit("gpu-terminal:frame", { terminalId: "t-scroll-burst" });
    emulator.park?.();

    const other = createNativeGpuEmulators()("t-scroll-other");

    await other.ready;
    other.show(host, false);
    await afterPaint();
    gateWrite = false;
    releaseAll(releaseWrites);
    await settle();

    const parkedCalls = ipc.calls
      .slice(beforeParkCalls)
      .filter(call => {
        // SAFETY: recorded gpu-terminal IPC payloads carry either `terminalId` or `mouse.terminalId`.
        const args = call.args as { terminalId?: string; mouse?: GpuMousePayload } | undefined;

        return (args?.terminalId ?? args?.mouse?.terminalId) === "t-scroll-burst";
      });

    const hideIndex = parkedCalls.findIndex(
      // SAFETY: `gpu_terminal_set_rect` arguments carry a boolean `visible` field.
      call => call.cmd === "plugin:gpu-terminal|gpu_terminal_set_rect" && (call.args as { visible?: boolean } | undefined)?.visible === false,
    );

    const secondWriteIndex = parkedCalls.findIndex(
      (call, index) => index > 0 && call.cmd === "plugin:gpu-terminal|gpu_terminal_write",
    );

    expect(hideIndex).toBeGreaterThan(-1);
    expect(secondWriteIndex).toBeGreaterThan(hideIndex);

    other.dispose();
    emulator.dispose();
    host.remove();
  });
});
