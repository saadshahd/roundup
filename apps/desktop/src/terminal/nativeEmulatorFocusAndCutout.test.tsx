import { clearMocks, mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import type { InvokeArgs } from "@tauri-apps/api/core";
import { emit } from "@tauri-apps/api/event";
import { cleanup, waitFor } from "@solidjs/testing-library";
import { createRoot } from "solid-js";
import { afterEach, describe, expect, it } from "vitest";
import { createKeystrokeProbe } from "../perf/keystrokes";
import { press } from "../perf/run";
import { info, terminal } from "../testing/nodes";
import { fromBase64 } from "./base64";
import { registerBubbleCutoutStack } from "./nativeBubbleCutout";
import { createNativeGpuEmulators } from "./nativeEmulator";
import { connectFakeProject, subscribed } from "./paneHarness";
import { createScreens } from "./screens";

type RecordedCall = { cmd: string; args: InvokeArgs | undefined };

type MockIpcResponse = void | null | boolean | string | { cols: number; rows: number } | Promise<void>;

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
  it("sets and clears --gpu-bubble-cutout on .centre-stack for visible GPU Bubbles", async () => {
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

  it("transfers native focus on sentinel.focus() even without a DOM focus event and orders probe.written before probe.rendered", async () => {
    const events: string[] = [];
    let resolveWrite: (() => void) | undefined;

    const ipc = setupMockIpc((cmd) => {
      if (cmd === "plugin:gpu-terminal|gpu_terminal_write") {
        return new Promise<void>((resolve) => { resolveWrite = resolve; });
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
    await emit("gpu-terminal:frame", { terminalId: "t-probe-order" });
    resolveWrite?.();
    await settle();

    expect(events.indexOf("written")).toBeGreaterThanOrEqual(0);
    expect(events.lastIndexOf("rendered")).toBeGreaterThan(events.indexOf("written"));

    emulator.dispose();
    host.remove();
  });

  it("delivers synthetic perf press(sentinel) through screens into terminal.write and completes keystroke probe", async () => {
    const ipc = setupMockIpc();

    const { app, connected } = await connectFakeProject([terminal("a")], [info("t-a")]);
    const writes: string[] = [];

    app.handlers["terminal.write"] = ({ data }) => {
      writes.push(new TextDecoder().decode(fromBase64(data)));

      return null;
    };

    let at = 0;
    const probe = createKeystrokeProbe(() => (at += 1), "a", () => "t-a", "run-1");

    const factory = createNativeGpuEmulators({
      input: probe.input,
      frame: probe.frame,
      encoding: probe.encoding,
      encoded: probe.encoded,
      arrived: probe.arrived,
      written: probe.written,
      rendered: probe.rendered,
      renderer: () => {},
    });

    const screens = createRoot(() => createScreens(connected, factory));
    const host = document.body.appendChild(document.createElement("div"));

    mockRect(host, { x: 0, y: 0, width: 800, height: 600 });
    screens.show("t-a", host, false);
    await subscribed(app, "t-a");
    await screens.emulatorFor("t-a").ready;
    await new Promise<void>(resolve => screens.emulatorFor("t-a").write(new Uint8Array(), resolve));
    await settle();

    const sentinel = host.querySelector<HTMLElement>(".gpu-terminal-sentinel");

    if (!sentinel) throw new Error("expected .gpu-terminal-sentinel");

    // listener-owner: test-local sentinel removed at end of test.
    sentinel.addEventListener("focus", (event) => event.stopImmediatePropagation(), true);
    sentinel.focus();

    const otherButton = document.body.appendChild(document.createElement("button"));

    otherButton.focus();
    await emit("gpu-terminal:focus", { terminalId: "t-a", focused: true });
    expect(document.activeElement).toBe(otherButton);

    sentinel.focus();
    const echoed = probe.keydown();

    press(sentinel);
    await waitFor(() => expect(writes).toEqual(["\x1b]777;run-1-0\x07a"]));

    const [firstWrite] = writes;

    if (!firstWrite) throw new Error("expected first write");

    const echoBytes = new TextEncoder().encode(firstWrite);

    app.emitBytes("t-a", echoBytes);
    await waitFor(() => expect(ipc.forCmd("gpu_terminal_write").map(c => c.args)).toContainEqual({ terminalId: "t-a", bytes: Array.from(echoBytes) }), { timeout: 1000 });
    await settle();
    await emit("gpu-terminal:frame", { terminalId: "t-a" });
    await Promise.race([echoed, new Promise<never>((_, reject) => setTimeout(() => reject(new Error("echoed timed out")), 1000))]);

    expect(probe.summary(0)).toMatchObject({ n: 1, dropped: 0 });
    screens.dispose();
    otherButton.remove();
    host.remove();
  });
});
