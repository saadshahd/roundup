import { clearMocks, mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import type { InvokeArgs } from "@tauri-apps/api/core";
import { afterEach, expect, it } from "vitest";
import { createNativeGpuEmulators } from "./nativeEmulator";

afterEach(() => clearMocks());

it("gt22_show_with_a_crop_sends_it_with_set_rect", async () => {
  const calls: { cmd: string; args: InvokeArgs | undefined }[] = [];

  mockWindows("main");
  mockIPC((cmd, args) => {
    calls.push({ cmd, args });

    return cmd.endsWith("gpu_terminal_set_rect") ? { cols: 80, rows: 24 } : null;
  });

  const host = document.createElement("div");

  document.body.append(host);
  host.getBoundingClientRect = () => ({ x: 40, y: 60, width: 800, height: 400, top: 60, left: 40, right: 840, bottom: 460, toJSON: () => ({}) });

  const emulator = createNativeGpuEmulators()("t-1");

  await emulator.ready;
  emulator.show(host, true, { cols: 2, rows: 1 });
  await expect.poll(() => calls.filter(c => c.cmd.endsWith("gpu_terminal_set_rect")).at(-1)?.args).toMatchObject({ terminalId: "t-1", crop: { cols: 2, rows: 1 } });
  emulator.dispose();
});
