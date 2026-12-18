import { cleanup, fireEvent, render, screen, waitFor, within } from "@solidjs/testing-library";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { Terminal } from "@xterm/xterm";
import { FitAddon } from "@xterm/addon-fit";
import { AppSettings } from "./AppSettings";
import { copy } from "./copy";
import { appSettings, saveAppSettings } from "./preferences";
import { isGpuTerminalEnabled } from "../terminal/lazyEmulator";
import { createFakeApp } from "../testing/fakeApp";
import { ToastHost } from "../testing/toastHost";

beforeEach(() => {
  vi.spyOn(Terminal.prototype, "open").mockImplementation(() => {});
  vi.spyOn(FitAddon.prototype, "fit").mockImplementation(() => {});
});

afterEach(async () => {
  cleanup();
  vi.restoreAllMocks();
  delete window.__ROUNDUP_GPU_TERMINAL__;
  await saveAppSettings({ gpuTerminal: false });
  localStorage.clear();
});

const openTerminalSettings = async () => {
  const app = createFakeApp();

  render(() => <ToastHost><AppSettings app={app} project={() => "/p"} /></ToastHost>);
  window.dispatchEvent(new Event("open-app-settings"));
  fireEvent.click(await screen.findByRole("tab", { name: copy.settingsTerminal }));

  return within(await screen.findByLabelText(copy.settingsTerminal, { selector: '[role="tabpanel"]' }));
};

it("gt8a_gpu_terminal_toggle_defaults_off_and_enables_opt_in", async () => {
  expect(appSettings().gpuTerminal).toBe(false);
  expect(isGpuTerminalEnabled()).toBe(false);

  const panel = await openTerminalSettings();
  const toggle = await waitFor(() => panel.getByRole("switch", { name: copy.gpuTerminal }));

  expect(toggle.getAttribute("aria-checked")).toBe("false");

  fireEvent.click(toggle);
  await waitFor(() => expect(appSettings().gpuTerminal).toBe(true));
  expect(isGpuTerminalEnabled()).toBe(true);
  expect(JSON.parse(localStorage.getItem("roundup:app-settings") ?? "null")).toEqual({ gpuTerminal: true });
});

it("gt8a_turning_gpu_terminal_off_restores_xterm_default_and_clears_legacy_flag", async () => {
  localStorage.setItem("roundup.gpuTerminal", "1");
  await saveAppSettings({ gpuTerminal: true });
  expect(isGpuTerminalEnabled()).toBe(true);

  const panel = await openTerminalSettings();
  const toggle = await waitFor(() => panel.getByRole("switch", { name: copy.gpuTerminal }));

  expect(toggle.getAttribute("aria-checked")).toBe("true");

  fireEvent.click(toggle);
  await waitFor(() => expect(appSettings().gpuTerminal).toBe(false));
  expect(localStorage.getItem("roundup.gpuTerminal")).toBeNull();
  expect(isGpuTerminalEnabled()).toBe(false);
});

it("gt8a_settings_search_finds_and_toggles_gpu_terminal", async () => {
  const app = createFakeApp();

  render(() => <ToastHost><AppSettings app={app} project={() => "/p"} /></ToastHost>);
  window.dispatchEvent(new Event("open-app-settings"));

  const search = await screen.findByRole("searchbox", { name: copy.settingsSearch });

  fireEvent.input(search, { target: { value: "gpu terminal" } });

  const [item] = await screen.findAllByRole("listitem");

  if (!item) throw new Error("expected matching GPU terminal setting");

  expect(item.textContent).toContain(copy.settingsPlace(copy.settingsTerminal, copy.groupExperimental));

  const toggle = within(item).getByRole("switch", { name: copy.gpuTerminal });

  fireEvent.click(toggle);
  await waitFor(() => expect(appSettings().gpuTerminal).toBe(true));
});
