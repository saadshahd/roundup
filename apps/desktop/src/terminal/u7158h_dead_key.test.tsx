import { clearMocks, mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import type { InvokeArgs } from "@tauri-apps/api/core";
import { cleanup, render, waitFor } from "@solidjs/testing-library";
import { flush } from "solid-js";
import { afterEach, expect, it, vi } from "vitest";
import { markDeadKey } from "../keys/dead";
import { ConnectedProjectContext } from "../state/connectedProject";
import { info, terminal } from "../testing/nodes";
import { ToastHost } from "../testing/toastHost";
import { createNativeGpuEmulators } from "./nativeEmulator";
import { afterPaint } from "./nativeSurfaceGeometry";
import { Pane } from "./Pane";
import { connectFakeProject } from "./paneHarness";

const setupMockIpc = () => {
  const calls: { cmd: string; args: InvokeArgs | undefined }[] = [];

  mockWindows("main");
  mockIPC((cmd, args) => {
    calls.push({ cmd, args });

    if (cmd === "plugin:gpu-terminal|gpu_terminal_set_rect") {
      // SAFETY: the emulator always invokes set_rect with a rect argument; the mock reads its size.
      const rect = (args as { rect: { width: number; height: number } }).rect;

      return { cols: Math.max(2, Math.floor(rect.width / 10)), rows: Math.max(1, Math.floor(rect.height / 20)) };
    }

    return null;
  }, { shouldMockEvents: true });

  return { forCmd: (name: string) => calls.filter(call => call.cmd === `plugin:gpu-terminal|${name}`) };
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
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

it("u7158h_a_dead_key_reaches_the_gpu_terminal_whole", async () => {
  const ipc = setupMockIpc();

  vi.stubGlobal("matchMedia", () => ({ matches: false, addListener() {}, removeListener() {}, addEventListener() {}, removeEventListener() {} }));

  const { app, connected } = await connectFakeProject([terminal("a")], [info("t-a")]);
  const factory = createNativeGpuEmulators();

  const { container } = render(() => (
    <ToastHost>
      <ConnectedProjectContext value={connected}>
        <Pane createEmulator={factory} />
      </ConnectedProjectContext>
    </ToastHost>
  ));

  const host = container.querySelector<HTMLElement>(".pane-screen");

  if (!host) throw new Error("expected .pane-screen");

  mockRect(host, { x: 0, y: 0, width: 800, height: 600 });
  connected.rail.select("a");
  flush();

  const sentinel = await waitFor(() => {
    const found = container.querySelector<HTMLElement>(".gpu-terminal-sentinel");

    if (!found) throw new Error("expected .gpu-terminal-sentinel");

    return found;
  });

  const away = document.createElement("button");

  container.append(away);
  away.focus();
  await waitFor(() => expect(ipc.forCmd("gpu_terminal_focus").at(-1)?.args).toEqual({ terminalId: "t-a", focused: false }));
  const before = ipc.forCmd("gpu_terminal_focus").length;

  const dead = new KeyboardEvent("keydown", { key: "Dead", bubbles: true, cancelable: true });

  away.dispatchEvent(dead);
  markDeadKey(dead);
  sentinel.focus();
  sentinel.dispatchEvent(new CompositionEvent("compositionstart", { bubbles: true }));
  await settle();

  expect(dead.defaultPrevented).toBe(false);
  expect(sentinel.getAttribute("contenteditable") === "plaintext-only").toBe(true);
  expect(ipc.forCmd("gpu_terminal_focus")).toHaveLength(before);

  sentinel.dispatchEvent(new CompositionEvent("compositionend", { data: "é", bubbles: true }));

  await waitFor(() => expect(ipc.forCmd("gpu_terminal_focus").at(-1)?.args).toEqual({ terminalId: "t-a", focused: true }));
  await waitFor(() => expect(app.calls.filter(call => call.method === "terminal.write")).toEqual([
    { method: "terminal.write", params: { id: "t-a", data: btoa(String.fromCharCode(0xc3, 0xa9)) } },
  ]));
});
