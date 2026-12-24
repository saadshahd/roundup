import { clearMocks, mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import { cleanup, fireEvent, waitFor } from "@solidjs/testing-library";
import { flush } from "solid-js";
import { afterEach, expect, it, vi } from "vitest";
import { appSettings } from "../settings/preferences";
import { createNativeGpuEmulators } from "../terminal/nativeEmulator";
import { bubbleChord, mountBubbles } from "./bubblesFixture";

afterEach(() => {
  cleanup();
  clearMocks();
  window.localStorage.clear();
});

it("gt4c_find_larger_and_reset_act_from_the_native_surface_focus_target", async () => {
  const sent: string[] = [];

  mockWindows("main");

  mockIPC((cmd) => {
    sent.push(cmd);

    if (cmd === "plugin:gpu-terminal|gpu_terminal_set_rect") return { cols: 80, rows: 24 };

    return null;
  }, { shouldMockEvents: true });
  vi.stubGlobal("matchMedia", () => ({ matches: false, addListener() {}, removeListener() {}, addEventListener() {}, removeEventListener() {} }));

  const mounted = await mountBubbles("a", undefined, undefined, true, undefined, createNativeGpuEmulators());

  const target = await waitFor(() => {
    const found = document.querySelector<HTMLElement>('.bubble:not([hidden]) .bubble-body [tabindex]');

    if (!found) throw new Error("expected the native focus target inside the Bubble body");

    return found;
  });

  target.focus();

  expect(document.activeElement).toBe(target);
  const writes = () => mounted.app.calls.filter((call) => call.method === "terminal.write").length;
  const before = writes();


  expect(bubbleChord("f", { altKey: true }, target).defaultPrevented).toBe(true);

  const find = await waitFor(() => {
    const input = document.querySelector<HTMLInputElement>('input[aria-label="Find in Terminal"]');

    if (!input) throw new Error("expected Find field");

    return input;
  });

  expect(document.activeElement).toBe(find);
  fireEvent.keyDown(find, { key: "Escape", code: "Escape" });
  flush();
  await waitFor(() => expect(document.querySelector('input[aria-label="Find in Terminal"]')).toBeNull());
  target.focus();

  const initial = appSettings().fontSize;
  let last = initial;

  for (let press = 0; press < 3; press++) {
    expect(bubbleChord("=", {}, target).defaultPrevented).toBe(true);
    const previous = last;

    await waitFor(() => expect(appSettings().fontSize).toBeGreaterThan(previous));
    last = appSettings().fontSize;
  }

  expect(bubbleChord("0", {}, target).defaultPrevented).toBe(true);
  await waitFor(() => expect(appSettings().fontSize).toBe(initial));
  expect(writes()).toBe(before);
});
