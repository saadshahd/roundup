import { clearMocks, mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import { createRoot, flush } from "solid-js";
import { afterEach, expect, it, vi } from "vitest";
import * as xterm from "@xterm/xterm";
import tokens from "../tokens.css?inline";
import { applyAppAppearance, saveAppSettings } from "../settings/preferences";
import { createNativeGpuEmulators } from "./nativeEmulator";
import { createXtermEmulators } from "./emulator";
import { themeToPalette } from "./nativeProtocol";
import { terminalThemeFor } from "./theme";

const style = document.createElement("style");

style.textContent = tokens;

document.head.append(style);

afterEach(() => { clearMocks(); vi.restoreAllMocks(); localStorage.clear(); });

const palette = () => themeToPalette(terminalThemeFor());

const settle = () => new Promise<void>(resolve => setTimeout(resolve, 0));

const nativeThemes = () => {
  const themes: { bg: unknown; cursor: unknown }[] = [];

  mockWindows("main");

  mockIPC((cmd, args) => {
    // SAFETY: the emulator sends set_theme with a theme argument.
    const sent = args as { theme: { bg: unknown; cursor: unknown } };

    if (cmd === "plugin:gpu-terminal|gpu_terminal_set_theme") themes.push(sent.theme);

    if (cmd === "plugin:gpu-terminal|gpu_terminal_set_rect") return { cols: 80, rows: 24 };
  });

  return themes;
};

const shown = () => {
  const host = document.createElement("div");

  document.body.append(host);
  vi.spyOn(host, "getBoundingClientRect").mockReturnValue({ x: 0, y: 0, left: 0, top: 0, right: 800, bottom: 400, width: 800, height: 400, toJSON() {} });

  return host;
};

it("ta2_a_gpu_terminal_sends_the_new_scheme_on_appearance_change", async () => {
  const stop = createRoot(dispose => {
    applyAppAppearance();

    return dispose;
  });

  const themes = nativeThemes();
  const emulator = createNativeGpuEmulators()("ta2");

  await emulator.ready;
  emulator.show(shown(), true);
  await settle();

  for (const mode of ["dark", "light", "dark"] as const) {
    const before = themes.length;

    await saveAppSettings({ mode });
    flush();
    await settle();

    expect(themes).toHaveLength(before + 1);
    expect(themes.at(-1)?.bg).toEqual(palette().bg);
  }

  emulator.dispose();
  stop();
});

it("gt35_a_gpu_terminal_draws_its_cursor_in_the_accent", async () => {
  const stop = createRoot(dispose => {
    applyAppAppearance();

    return dispose;
  });

  const themes = nativeThemes();
  const emulator = createNativeGpuEmulators()("gt35");

  await emulator.ready;
  emulator.show(shown(), true);

  for (const [mode, accent] of [["light", { r: 178, g: 51, b: 0, a: 255 }], ["dark", { r: 252, g: 106, b: 62, a: 255 }]] as const) {
    await saveAppSettings({ mode });
    flush();
    await settle();

    expect(themes.at(-1)?.cursor).toEqual(accent);
  }

  emulator.dispose();
  stop();
});

it("ta3_a_terminal_hidden_during_the_switch_shows_the_new_scheme", async () => {
  const stop = createRoot(dispose => {
    applyAppAppearance();

    return dispose;
  });

  const themes = nativeThemes();
  const spy = vi.spyOn(xterm, "Terminal");
  const hiddenXterm = createXtermEmulators()("ta3-x");
  const hiddenNative = createNativeGpuEmulators()("ta3-n");

  await hiddenNative.ready;
  await saveAppSettings({ mode: "dark" });
  flush();
  await settle();

  expect(themes).toEqual([]);
  expect(spy.mock.instances.at(0)?.options.theme?.background).toBe(terminalThemeFor().background);

  hiddenNative.show(shown(), true);
  await settle();

  expect(themes.at(-1)?.bg).toEqual(palette().bg);
  hiddenNative.dispose();
  hiddenXterm.dispose();
  stop();
});
