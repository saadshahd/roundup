import { clearMocks, mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import type { InvokeArgs } from "@tauri-apps/api/core";
import { emit } from "@tauri-apps/api/event";
import { cleanup } from "@solidjs/testing-library";
import { afterEach, describe, expect, it } from "vitest";
import { registerBubbleCutoutStack } from "./nativeBubbleCutout";
import { createNativeGpuEmulators } from "./nativeEmulator";
import { afterPaint } from "./nativeSurfaceGeometry";
import { createRecorder } from "../perf/recorder";
import { press } from "../perf/run";

type RecordedCall = { cmd: string; args: InvokeArgs | undefined };

type MockIpcResponse = void | null | boolean | string | number | { cols: number; rows: number } | Promise<void | number | { cols: number; rows: number }>;

const setupMockIpc = (override?: (cmd: string, args: InvokeArgs | undefined) => MockIpcResponse | undefined) => {
  const calls: RecordedCall[] = [];

  mockWindows("main");
  mockIPC((cmd, args) => {
    calls.push({ cmd, args });

    if (override) {
      const overridden = override(cmd, args);

      if (overridden !== undefined) return overridden;
    }

    if (cmd === "plugin:gpu-terminal|gpu_terminal_set_rect") {
      // SAFETY: the emulator always invokes set_rect with a rect argument; the mock reads its size.
      const rect = (args as { rect: { width: number; height: number } }).rect;

      return { cols: Math.max(2, Math.floor(rect.width / 10)), rows: Math.max(1, Math.floor(rect.height / 20)) };
    }

    return null;
  }, { shouldMockEvents: true });

  return {
    forCmd: (name: string) => calls.filter((c) => c.cmd === `plugin:gpu-terminal|${name}`),
  };
};

const settle = async () => {
  await Promise.resolve();
  await new Promise((resolve) => setTimeout(resolve, 20));
};

const mockRect = (el: HTMLElement, rect: { x: number; y: number; width: number; height: number }) => {
  Object.defineProperty(el, "getBoundingClientRect", {
    configurable: true,
    value: () => ({
      x: rect.x,
      y: rect.y,
      left: rect.x,
      top: rect.y,
      right: rect.x + rect.width,
      bottom: rect.y + rect.height,
      width: rect.width,
      height: rect.height,
      toJSON: () => rect,
    }),
  });
};

afterEach(() => {
  registerBubbleCutoutStack(null);
  cleanup();
  clearMocks();
});

describe("NativeEmulator bubble cutout, focus handoff, and perf keystroke probe", () => {
  it("gt3_bubble_cutout: sets and clears --gpu-bubble-cutout on .centre-stack for visible GPU Bubbles", async () => {
    setupMockIpc();

    const stack = document.createElement("div");

    stack.className = "centre-stack";
    const area = document.createElement("div");

    area.className = "project-center-area";
    area.getBoundingClientRect = () => new DOMRect(300, 32, 1000, 800);
    stack.append(area);
    document.body.append(stack);
    registerBubbleCutoutStack(stack, area);

    const bubble = document.createElement("div");

    bubble.className = "bubble";
    const body = document.createElement("div");

    body.className = "bubble-body";
    body.getBoundingClientRect = () => new DOMRect(400, 132, 600, 500);
    bubble.append(body);
    document.body.append(bubble);

    const emulator = createNativeGpuEmulators()("t-bubble-cutout");

    await emulator.ready;
    emulator.show(body, false);
    await settle();

    expect(stack.dataset.gpuBubbleCutout).toBe("true");
    expect(stack.style.getPropertyValue("--gpu-bubble-cutout")).toContain("100px 100px, 700px 100px, 700px 600px, 100px 600px");

    emulator.park?.();
    expect(stack.dataset.gpuBubbleCutout).toBeUndefined();
    expect(stack.style.getPropertyValue("--gpu-bubble-cutout")).toBe("");

    emulator.dispose();
    bubble.remove();
    stack.remove();
  });

  it("gt3_bubble_backed_before_transparent: a GPU Bubble stays opaque and cuts no centre hole until its own surface has shown", async () => {
    const shown = Promise.withResolvers<{ cols: number; rows: number }>();

    // SAFETY: the emulator always invokes set_rect with a `visible` argument; the mock holds only the visible call.
    setupMockIpc((cmd, args) => cmd === "plugin:gpu-terminal|gpu_terminal_set_rect" && (args as { visible: boolean }).visible ? shown.promise : undefined);

    const stack = document.createElement("div");

    stack.className = "centre-stack";
    const area = document.createElement("div");

    area.className = "project-center-area";
    area.getBoundingClientRect = () => new DOMRect(300, 32, 1000, 800);
    stack.append(area);
    document.body.append(stack);
    registerBubbleCutoutStack(stack, area);

    const bubble = document.createElement("div");

    bubble.className = "bubble";
    const body = document.createElement("div");

    body.className = "bubble-body";
    body.getBoundingClientRect = () => new DOMRect(400, 132, 600, 500);
    bubble.append(body);
    document.body.append(bubble);

    const emulator = createNativeGpuEmulators()("t-bubble-backed");

    await emulator.ready;
    emulator.show(body, false);
    await settle();

    expect(body.dataset.gpuTerminal).toBeUndefined();
    expect(stack.dataset.gpuBubbleCutout).toBeUndefined();

    shown.resolve({ cols: 60, rows: 25 });
    await settle();

    expect(body.dataset.gpuTerminal).toBe("true");
    expect(stack.dataset.gpuBubbleCutout).toBe("true");
    expect(stack.style.getPropertyValue("--gpu-bubble-cutout")).toContain("100px 100px, 700px 100px, 700px 600px, 100px 600px");

    emulator.park?.();
    expect(body.dataset.gpuTerminal).toBeUndefined();
    expect(stack.dataset.gpuBubbleCutout).toBeUndefined();

    emulator.dispose();
    bubble.remove();
    stack.remove();
  });

  it("u3761_gpu_bubble_focus_marks_centre_stack_for_scrim: tracks GPU Bubble focus across blur, bind, park, and dispose without triggering on centre panes", async () => {
    setupMockIpc();

    const stack = document.createElement("div");

    stack.className = "centre-stack";
    const area = document.createElement("div");

    area.className = "project-center-area";
    area.getBoundingClientRect = () => new DOMRect(300, 32, 1000, 800);
    stack.append(area);
    document.body.append(stack);
    registerBubbleCutoutStack(stack, area);

    const pane = document.createElement("div");

    pane.className = "pane-screen";
    pane.getBoundingClientRect = () => new DOMRect(300, 32, 1000, 800);
    area.append(pane);

    const bubble = document.createElement("div");

    bubble.className = "bubble";
    const body = document.createElement("div");

    body.className = "bubble-body";
    body.getBoundingClientRect = () => new DOMRect(400, 132, 600, 500);
    bubble.append(body);
    document.body.append(bubble);

    const factory = createNativeGpuEmulators();
    const centre = factory("t-centre");
    const floating = factory("t-bubble-scrim");

    await Promise.all([centre.ready, floating.ready]);
    centre.show(pane, true);
    floating.show(body, false);
    await settle();
    expect(stack.dataset.gpuBubbleFocused).toBeUndefined();

    floating.focus();
    await settle();
    expect(stack.dataset.gpuBubbleFocused).toBe("true");

    floating.bind?.("t-bubble-renamed");
    expect(stack.dataset.gpuBubbleFocused).toBe("true");

    await emit("gpu-terminal:focus", { terminalId: "t-bubble-scrim", focused: false });
    await settle();
    expect(stack.dataset.gpuBubbleFocused).toBeUndefined();

    floating.focus();
    await settle();
    expect(stack.dataset.gpuBubbleFocused).toBe("true");

    floating.park?.();
    expect(stack.dataset.gpuBubbleFocused).toBeUndefined();

    floating.show(body, true);
    await afterPaint();
    await settle();
    expect(stack.dataset.gpuBubbleFocused).toBe("true");

    floating.dispose();
    expect(stack.dataset.gpuBubbleFocused).toBeUndefined();

    centre.dispose();
    bubble.remove();
    stack.remove();
  });

  it("gt4_sentinel_focus: transfers native focus on sentinel.focus() even without a DOM focus event and orders probe.written before probe.rendered", async () => {
    const events: string[] = [];
    let resolveWrite: ((write: number) => void) | undefined;

    const ipc = setupMockIpc((cmd) => {
      if (cmd === "plugin:gpu-terminal|gpu_terminal_write") {
        return new Promise<number>((resolve) => { resolveWrite = resolve; });
      }

      return undefined;
    });

    const host = document.createElement("div");

    mockRect(host, { x: 0, y: 0, width: 800, height: 600 });
    document.body.append(host);

    const emulator = createNativeGpuEmulators({
      input: () => void events.push("input"),
      encoding: () => void events.push("encoding"),
      encoded: () => void events.push("encoded"),
      arrived: () => void events.push("arrived"),
      written: () => void events.push("written"),
      rendered: () => void events.push("rendered"),
      renderer: () => {},
    })("t-probe-order");

    await emulator.ready;
    emulator.show(host, false);
    await settle();

    const sentinel = host.querySelector<HTMLElement>(".gpu-terminal-sentinel");

    if (!sentinel) throw new Error("expected .gpu-terminal-sentinel");

    const focusChanges: boolean[] = [];

    emulator.onFocusChange?.((focused) => focusChanges.push(focused));
    // listener-owner: test-local sentinel removed at end of test.
    sentinel.addEventListener("focus", (event) => event.stopImmediatePropagation(), true);
    sentinel.focus();
    await settle();

    expect(focusChanges).toEqual([true]);
    expect(ipc.forCmd("gpu_terminal_focus").at(-1)?.args).toEqual({ terminalId: "t-probe-order", focused: true });

    emulator.write(new TextEncoder().encode("a"));
    await emit("gpu-terminal:frame", { terminalId: "t-probe-order", drawnWrites: 1 });
    resolveWrite?.(1);
    await settle();

    expect(events.indexOf("written")).toBeGreaterThanOrEqual(0);
    expect(events.lastIndexOf("rendered")).toBeGreaterThan(events.indexOf("written"));

    emulator.dispose();
    host.remove();
  });

  it("gt10_clock_stops_at_the_presented_frame: a frame sent before the draw, or drawn without the key's bytes, does not end the key", async () => {
    setupMockIpc((cmd) => cmd === "plugin:gpu-terminal|gpu_terminal_write" ? 7 : undefined);

    let at = 0;
    const recorder = createRecorder(() => at, "run", () => "t-clock", undefined, createNativeGpuEmulators);
    const emulator = recorder.createEmulator("t-clock");
    const host = document.createElement("div");

    mockRect(host, { x: 0, y: 0, width: 800, height: 600 });
    document.body.append(host);
    await emulator.ready;
    emulator.show(host, false);
    await settle();
    expect(recorder.painter).toThrow("presented no frame");

    const frameAt = async (time: number, drawnWrites?: number) => {
      at = time;
      await emit("gpu-terminal:frame", { terminalId: "t-clock", ...drawnWrites !== undefined && { drawnWrites } });
    };

    emulator.onInput((bytes) => emulator.write(bytes));
    void recorder.probe.keydown();
    const sentinel = host.querySelector<HTMLElement>(".gpu-terminal-sentinel");

    if (!sentinel) throw new Error("the GPU Terminal has no sentinel");

    press(sentinel);
    await frameAt(1);
    await settle();
    await frameAt(2);
    await frameAt(3, 6);
    expect(recorder.probe.summary(0).n).toBe(0);
    expect(recorder.painter).toThrow("presented no frame");

    await frameAt(9, 7);
    expect(recorder.probe.summary(0)).toMatchObject({ n: 1, p50: 9 });
    expect(recorder.painter()).toBe("gpu");

    emulator.dispose();
    host.remove();
  });

  it("gt10_a_refused_attach_is_not_a_gpu_run: the probe stops instead of naming a renderer", async () => {
    setupMockIpc((cmd) => cmd === "plugin:gpu-terminal|gpu_terminal_attach" ? Promise.reject(new Error("not allowed by ACL")) : undefined);

    const recorder = createRecorder(() => 1, "run", () => "t-refused", undefined, createNativeGpuEmulators);
    const emulator = recorder.createEmulator("t-refused");
    const host = document.createElement("div");

    mockRect(host, { x: 0, y: 0, width: 800, height: 600 });
    document.body.append(host);
    await emulator.ready;
    emulator.show(host, false);
    await settle();

    expect(recorder.painter).toThrow("no native surface");

    emulator.dispose();
    host.remove();
  });

  it("gt10_press_sentinel: a synthetic keydown on the sentinel reaches the probe once, carries the run's marker to the input listeners and never types a printable key twice", async () => {
    setupMockIpc();

    const recorder = createRecorder(() => 1, "run", () => "t-press", undefined, createNativeGpuEmulators);
    const emulator = recorder.createEmulator("t-press");
    const host = document.createElement("div");

    mockRect(host, { x: 0, y: 0, width: 800, height: 600 });
    document.body.append(host);
    await emulator.ready;
    emulator.show(host, false);
    await settle();

    const sentinel = host.querySelector<HTMLElement>(".gpu-terminal-sentinel");

    if (!sentinel) throw new Error("expected .gpu-terminal-sentinel");

    const sent: string[] = [];
    const keypresses: Event[] = [];

    emulator.onInput((bytes) => sent.push(new TextDecoder().decode(bytes)));
    // listener-owner: test-local sentinel removed at end of test.
    sentinel.addEventListener("keypress", (event) => keypresses.push(event));

    void recorder.probe.keydown();
    press(sentinel);

    expect(sent).toEqual([expect.stringMatching(/^\x1b\]777;run-0\x07a$/)]);
    expect(keypresses).toEqual([]);

    emulator.dispose();
    host.remove();
  });
});
