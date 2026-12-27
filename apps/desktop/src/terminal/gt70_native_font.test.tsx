import { clearMocks, mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import type { InvokeArgs } from "@tauri-apps/api/core";
import { afterEach, expect, it, vi } from "vitest";
import { saveAppSettings } from "../settings/preferences";
import { createNativeGpuEmulators } from "./nativeEmulator";

const showTerminal = async (missing: string[]) => {
  const fonts: (InvokeArgs | undefined)[] = [];

  mockWindows("main");
  mockIPC((cmd, args) => {
    if (cmd.endsWith("gpu_terminal_set_rect")) return { cols: 80, rows: 24 };

    if (!cmd.endsWith("gpu_terminal_set_font")) return null;

    fonts.push(args);

    return missing;
  });

  const host = document.createElement("div");

  document.body.append(host);

  const emulator = createNativeGpuEmulators()("t-1");

  await emulator.ready;
  emulator.show(host, true);
  await expect.poll(() => fonts.length).toBeGreaterThan(0);

  return { emulator, fonts };
};

afterEach(() => {
  clearMocks();
  vi.restoreAllMocks();
});

it("gt70_a_family_the_computer_lacks_is_logged", async () => {
  const warn = vi.spyOn(console, "warn").mockImplementation(() => {});
  const { emulator } = await showTerminal(["Absent"]);

  await expect.poll(() => warn.mock.calls).toContainEqual([expect.stringContaining("fallback face"), ["Absent"]]);
  emulator.dispose();
});

it("gt71_weight_and_letter_spacing_from_settings_reach_the_native_terminal", async () => {
  const { emulator, fonts } = await showTerminal([]);

  await saveAppSettings({ fontWeight: 600 });
  await expect.poll(() => fonts.at(-1)).toMatchObject({ font: { weight: 600 } });
  await saveAppSettings({ letterSpacing: 1.5 });
  await expect.poll(() => fonts.at(-1)).toMatchObject({ font: { weight: 600, letterSpacing: 1.5 } });
  emulator.dispose();
});
