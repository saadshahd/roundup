import { afterEach, expect, it, vi } from "vitest";
import * as xterm from "@xterm/xterm";
import { createRoot, flush } from "solid-js";
import tokens from "../tokens.css?inline";
import { applyAppAppearance, saveAppSettings } from "../settings/preferences";
import { createXtermEmulators } from "./emulator";
import { terminalThemeFor } from "./theme";

const style = document.createElement("style");

style.textContent = tokens;

document.head.append(style);

afterEach(() => { vi.restoreAllMocks(); localStorage.clear(); });

it("ta1_an_xterm_terminal_repaints_when_appearance_changes", async () => {
  const stop = createRoot(dispose => {
    applyAppAppearance();

    return dispose;
  });

  const spy = vi.spyOn(xterm, "Terminal");
  const emulator = createXtermEmulators()("ta1");
  const painted = (index: number) => spy.mock.instances.at(index)?.options.theme?.background;
  const seen: (string | undefined)[] = [];

  for (const mode of ["dark", "light", "dark"] as const) {
    await saveAppSettings({ mode });
    flush();
    expect(document.documentElement.dataset.mode).toBe(mode);
    expect(painted(0)).toBe(terminalThemeFor().background);
    seen.push(painted(0));
  }

  expect(seen[0]).not.toBe(seen[1]);

  const late = createXtermEmulators()("ta1-late");

  expect(painted(-1)).toBe(seen[2]);
  late.dispose();
  emulator.dispose();
  stop();
});
