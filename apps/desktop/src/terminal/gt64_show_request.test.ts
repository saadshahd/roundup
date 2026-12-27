import { clearMocks } from "@tauri-apps/api/mocks";
import { afterEach, expect, it, vi } from "vitest";
import { createNativeGpuEmulators } from "./nativeEmulator";
import { afterPaint } from "./nativeSurfaceGeometry";
import { mockRect, setupMockIpc, settle } from "../testing/nativeEmulatorHarness";

afterEach(() => {
  clearMocks();
  vi.restoreAllMocks();
  document.body.replaceChildren();
});

it("gt64_a_kept_terminal_asks_for_its_place_in_the_turn_that_shows_it", async () => {
  const ipc = setupMockIpc();
  const host = document.body.appendChild(document.createElement("div"));
  const emulator = createNativeGpuEmulators()("kept");
  const visible = () => ipc.forCmd("gpu_terminal_set_rect").filter(call => call.args && "visible" in call.args && call.args.visible).length;

  mockRect(host, { x: 200, y: 38, width: 800, height: 600 });
  await emulator.ready;
  emulator.show(host, false);
  await vi.waitFor(() => expect(visible()).toBeGreaterThan(0));
  emulator.park?.();
  await afterPaint();
  await settle();
  await vi.waitFor(() => expect(ipc.forCmd("gpu_terminal_set_rect").at(-1)?.args).toMatchObject({ visible: false }));

  const before = visible();

  emulator.show(host, false);
  expect(visible()).toBe(before + 1);
  emulator.dispose();
  await settle();
});
