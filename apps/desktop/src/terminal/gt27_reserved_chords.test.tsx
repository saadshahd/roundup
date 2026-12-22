import { clearMocks } from "@tauri-apps/api/mocks";
import { createRoot } from "solid-js";
import { afterEach, expect, it } from "vitest";
import { appChordsWithoutCommand, registerKeys } from "../keys/registry";
import { createNativeGpuEmulators } from "./nativeEmulator";
import { setupMockIpc } from "../testing/nativeEmulatorHarness";

afterEach(() => clearMocks());

const run = () => {};

const option1 = { key: "1", shift: false, control: false, option: true, command: false };

it("gt27_the_app_scope_chords_without_cmd_are_the_reserved_set", () => {
  createRoot(dispose => {
    registerKeys({ kind: "app" }, [
      { chords: ["alt+Digit1", "ctrl+shift+KeyY", "meta+KeyN", "alt+meta+KeyN", "shift+KeyA", "alt+Backspace"], run },
    ]);
    registerKeys({ kind: "region", element: () => undefined }, [{ chords: ["alt+Digit2"], run }]);

    expect(appChordsWithoutCommand()).toEqual([option1, { key: "y", shift: true, control: true, option: false, command: false }]);
    dispose();
  });

  expect(appChordsWithoutCommand()).toEqual([]);
});

it("gt27_attach_sends_the_reserved_chords_to_the_surface", async () => {
  const { forCmd } = setupMockIpc();
  const host = document.createElement("div");

  document.body.append(host);
  host.getBoundingClientRect = () => ({ x: 0, y: 0, width: 800, height: 400, top: 0, left: 0, right: 800, bottom: 400, toJSON: () => ({}) });

  await createRoot(async dispose => {
    registerKeys({ kind: "app" }, [{ chords: ["alt+Digit1"], run }]);

    const emulator = createNativeGpuEmulators()("t-27");

    await emulator.ready;
    emulator.show(host, true);
    await expect.poll(() => forCmd("gpu_terminal_set_reserved_chords").at(-1)?.args).toEqual({ terminalId: "t-27", chords: [option1] });
    emulator.dispose();
    dispose();
  });
});
