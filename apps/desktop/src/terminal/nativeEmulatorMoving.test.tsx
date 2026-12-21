import { clearMocks, mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import { cleanup } from "@solidjs/testing-library";
import { afterEach, describe, expect, it, vi } from "vitest";
import { setResizeDragging } from "../resize/dragging";
import { createNativeGpuEmulators } from "./nativeEmulator";
import { afterPaint } from "./nativeSurfaceGeometry";

const rectXs: number[] = [];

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

const nextFrame = () => new Promise<void>(resolve => requestAnimationFrame(() => resolve()));

const settle = () => new Promise<void>(resolve => setTimeout(resolve, 0));

afterEach(async () => {
  setResizeDragging(false);
  cleanup();
  await afterPaint();
  await settle();
  clearMocks();
  rectXs.length = 0;
  vi.restoreAllMocks();
});

describe("NativeEmulator moving loop", () => {
  it("gt23_moving_loop_stops_when_layout_settles", async () => {
    mockWindows("main");
    mockIPC((cmd, args) => {
      if (cmd === "plugin:gpu-terminal|gpu_terminal_set_rect") {
        // SAFETY: the emulator always invokes set_rect with a rect argument; the mock reads its x.
        rectXs.push((args as { rect: { x: number } }).rect.x);

        return { cols: 80, rows: 20 };
      }

      return null;
    }, { shouldMockEvents: true });
    const host = document.createElement("div");

    document.body.append(host);
    mockRect(host, { x: 40, y: 60, width: 800, height: 400 });

    const emulator = createNativeGpuEmulators()("t-1");

    await emulator.ready;
    emulator.show(host, true);
    await settle();

    setResizeDragging(true);
    await nextFrame();
    mockRect(host, { x: 90, y: 60, width: 800, height: 400 });
    await nextFrame();
    await nextFrame();

    setResizeDragging(false);
    await settle();
    await nextFrame();

    const frames = vi.spyOn(window, "requestAnimationFrame");

    await new Promise<void>(resolve => setTimeout(resolve, 80));

    expect(frames).not.toHaveBeenCalled();

    expect(rectXs.at(-1)).toBe(90);
    emulator.dispose();
  });
});
