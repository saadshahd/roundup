import { makeEventListener } from "@solid-primitives/event-listener";
import { clearMocks, mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import { emit } from "@tauri-apps/api/event";
import { afterEach, expect, it, vi } from "vitest";
import { createNativeGpuEmulators } from "./nativeEmulator";

afterEach(() => {
  clearMocks();
  window.getSelection()?.removeAllRanges();
  document.body.replaceChildren();
});

it("gt56_a_right_click_offers_the_highlight_to_the_system_menu", async () => {
  mockWindows("main");
  mockIPC(cmd => (cmd.endsWith("gpu_terminal_set_rect") ? { cols: 80, rows: 24 } : null), { shouldMockEvents: true });

  const host = document.createElement("div");
  const refuse = vi.fn((event: MouseEvent) => event.preventDefault());

  document.body.append(host);
  const release = makeEventListener(window, "contextmenu", refuse);

  const emulator = createNativeGpuEmulators()("t-menu");

  await emulator.ready;
  emulator.show(host, true);
  await emit("gpu-terminal:frame", { terminalId: "t-menu", selection: "make check" });

  const surface = host.querySelector<HTMLElement>(".gpu-terminal-surface");

  if (!surface) throw new Error("expected .gpu-terminal-surface");

  const menu = new MouseEvent("contextmenu", { button: 2, clientX: 40, clientY: 60, bubbles: true, cancelable: true });

  surface.dispatchEvent(menu);
  expect(window.getSelection()?.toString()).toBe("make check");
  expect(menu.defaultPrevented).toBe(false);

  release();
  emulator.dispose();
});
