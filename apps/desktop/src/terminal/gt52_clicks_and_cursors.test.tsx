import { clearMocks, mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import type { InvokeArgs } from "@tauri-apps/api/core";
import { emit } from "@tauri-apps/api/event";
import { cleanup } from "@solidjs/testing-library";
import { afterEach, describe, expect, it, vi } from "vitest";
import tokens from "../tokens.css?raw";
import styles from "./styles.css?raw";
import { createNativeGpuEmulators } from "./nativeEmulator";
import { createNativeCaller, type GpuMousePayload } from "./nativeProtocol";

const mockRect = (element: HTMLElement, rect: { x: number; y: number; width: number; height: number }) => {
  vi.spyOn(element, "getBoundingClientRect").mockReturnValue({
    x: rect.x,
    y: rect.y,
    left: rect.x,
    top: rect.y,
    width: rect.width,
    height: rect.height,
    right: rect.x + rect.width,
    bottom: rect.y + rect.height,
    toJSON: () => rect,
  });
};

const settle = async () => {
  await Promise.resolve();
  await Promise.resolve();
  await new Promise(resolve => setTimeout(resolve, 20));
};

const pointerPayload = (action: "down" | "up" | "move" | "scroll"): GpuMousePayload => ({
  terminalId: "t-52",
  action,
  button: action === "move" ? -1 : 0,
  clickCount: action === "move" ? 0 : 1,
  x: 12,
  y: 12,
  shift: false,
  control: false,
  option: false,
  command: false,
  deltaX: null,
  deltaY: null,
  precise: null,
  deltaMode: null,
});

describe("GT52 clicks and cursors", () => {
  afterEach(() => {
    cleanup();
    clearMocks();
    vi.restoreAllMocks();
    document.head.innerHTML = "";
    document.body.innerHTML = "";
  });

  it("gt52_surface_shows_text_cursor_by_default_and_pointer_on_hover", async () => {
    const style = document.createElement("style");

    style.textContent = tokens + styles;
    document.head.append(style);

    mockWindows("main");
    mockIPC((cmd) => {
      if (cmd === "plugin:gpu-terminal|gpu_terminal_set_rect") return { cols: 80, rows: 24 };

      return null;
    }, { shouldMockEvents: true });

    const host = document.createElement("div");

    document.body.append(host);
    mockRect(host, { x: 0, y: 0, width: 800, height: 400 });

    const emulator = createNativeGpuEmulators()("t-52-cursor");

    await emulator.ready;
    emulator.show(host, true);
    await settle();

    const surface = host.querySelector<HTMLElement>(".gpu-terminal-surface");
    const sentinel = host.querySelector<HTMLElement>(".gpu-terminal-sentinel");

    if (!surface || !sentinel) throw new Error("expected .gpu-terminal-surface and .gpu-terminal-sentinel");

    expect(surface.style.cursor).toBe("");

    await emit("gpu-terminal:hover", { terminalId: "t-52-cursor", segments: [{ row: 0, startCol: 0, endCol: 10 }] });
    expect(surface.style.cursor).toBe("pointer");

    await emit("gpu-terminal:hover", { terminalId: "t-52-cursor", segments: null });
    expect(surface.style.cursor).toBe("");

    emulator.dispose();
  });

  it("gt52_pointer_caller_bypasses_in_flight_output_writes_after_attach", async () => {
    const ran: string[] = [];
    let releaseWrite: () => void = () => {};

    const writeGate = new Promise<void>((resolve) => { releaseWrite = resolve; });

    mockWindows("main");
    mockIPC((cmd) => {
      const name = cmd.replace("plugin:gpu-terminal|", "");

      ran.push(name);

      if (name === "gpu_terminal_write") return writeGate;

      return undefined;
    });

    const caller = createNativeCaller();

    await caller.call("gpu_terminal_attach", { terminalId: "t-52", rect: { x: 0, y: 0, width: 800, height: 400 }, dpr: 1 });
    const write = caller.call("gpu_terminal_write", { terminalId: "t-52", bytes: new Uint8Array([97]) });
    const down = caller.call("gpu_terminal_mouse", { mouse: pointerPayload("down") });
    const up = caller.call("gpu_terminal_mouse", { mouse: pointerPayload("up") });

    await Promise.all([down, up]);
    expect(ran).toEqual([
      "gpu_terminal_attach",
      "gpu_terminal_write",
      "gpu_terminal_mouse",
      "gpu_terminal_mouse",
    ]);

    releaseWrite();
    await write;
  });

  it("gt52_focus_click_wheel_and_paste_preserve_user_order_while_bypassing_output", async () => {
    const ran: string[] = [];
    let releaseWrite: () => void = () => {};

    const writeGate = new Promise<void>((resolve) => { releaseWrite = resolve; });

    mockWindows("main");
    mockIPC((cmd, args: InvokeArgs | undefined) => {
      const name = cmd.replace("plugin:gpu-terminal|", "");

      if (name === "gpu_terminal_mouse" && args && !Array.isArray(args) && !(args instanceof ArrayBuffer) && !(args instanceof Uint8Array)) {
        // SAFETY: gpu_terminal_mouse is always invoked with `{ mouse: GpuMousePayload }`.
        const mouse = (args as { mouse?: GpuMousePayload }).mouse;

        ran.push(`mouse:${mouse?.action ?? "unknown"}`);
      } else {
        ran.push(name);
      }

      if (name === "gpu_terminal_write") return writeGate;

      return undefined;
    });

    const caller = createNativeCaller();

    await caller.call("gpu_terminal_attach", { terminalId: "t-52-order", rect: { x: 0, y: 0, width: 800, height: 400 }, dpr: 1 });
    const write = caller.call("gpu_terminal_write", { terminalId: "t-52-order", bytes: new Uint8Array([97]) });
    const focus = caller.call("gpu_terminal_focus", { terminalId: "t-52-order", focused: true });
    const down = caller.call("gpu_terminal_mouse", { mouse: { ...pointerPayload("down"), terminalId: "t-52-order" } });
    const scroll = caller.call("gpu_terminal_mouse", { mouse: { ...pointerPayload("scroll"), terminalId: "t-52-order", deltaY: 12 } });
    const up = caller.call("gpu_terminal_mouse", { mouse: { ...pointerPayload("up"), terminalId: "t-52-order" } });
    const paste = caller.call("gpu_terminal_paste", { terminalId: "t-52-order", text: "hi" });

    await Promise.all([focus, down, scroll, up, paste]);
    expect(ran).toEqual([
      "gpu_terminal_attach",
      "gpu_terminal_write",
      "gpu_terminal_focus",
      "mouse:down",
      "mouse:scroll",
      "mouse:up",
      "gpu_terminal_paste",
    ]);

    releaseWrite();
    await write;
  });

  it("gt52_first_pointermove_dispatches_without_waiting_for_animation_frame", async () => {
    const mouseActions: string[] = [];

    mockWindows("main");
    mockIPC((cmd, args: InvokeArgs | undefined) => {
      if (cmd === "plugin:gpu-terminal|gpu_terminal_set_rect") return { cols: 80, rows: 24 };

      if (cmd === "plugin:gpu-terminal|gpu_terminal_mouse" && args && !Array.isArray(args) && !(args instanceof ArrayBuffer) && !(args instanceof Uint8Array)) {
        // SAFETY: gpu_terminal_mouse is always invoked with `{ mouse: GpuMousePayload }`.
        const mouse = (args as { mouse?: GpuMousePayload }).mouse;

        if (mouse) mouseActions.push(mouse.action);
      }

      return null;
    }, { shouldMockEvents: true });

    const host = document.createElement("div");

    document.body.append(host);
    mockRect(host, { x: 0, y: 0, width: 800, height: 400 });

    const emulator = createNativeGpuEmulators()("t-52-move");

    await emulator.ready;
    emulator.show(host, true);
    await settle();

    const surface = host.querySelector<HTMLElement>(".gpu-terminal-surface");

    if (!surface) throw new Error("expected .gpu-terminal-surface");

    const raf = vi.spyOn(window, "requestAnimationFrame").mockImplementation(() => 1);

    surface.dispatchEvent(new PointerEvent("pointermove", { clientX: 20, clientY: 20, button: -1, buttons: 0, bubbles: true }));
    await Promise.resolve();
    await Promise.resolve();

    expect(mouseActions).toEqual(["move"]);
    expect(raf).not.toHaveBeenCalled();

    emulator.dispose();
  });
});
