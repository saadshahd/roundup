import { clearMocks } from "@tauri-apps/api/mocks";
import { afterEach, expect, it } from "vitest";
import { prepareGpuTerminal } from "./lazyEmulator";
import { setupMockIpc } from "../testing/nativeEmulatorHarness";

afterEach(() => {
  clearMocks();
  delete window.__ROUNDUP_GPU_TERMINAL__;
});

it("gt63_a_launch_prepares_the_gpu_terminal_only_when_it_is_on", async () => {
  const ipc = setupMockIpc();

  await prepareGpuTerminal();
  expect(ipc.forCmd("gpu_terminal_prepare")).toHaveLength(0);

  window.__ROUNDUP_GPU_TERMINAL__ = true;
  await prepareGpuTerminal();
  expect(ipc.forCmd("gpu_terminal_prepare")).toHaveLength(1);
});
