import { afterEach, expect, it, vi } from "vitest";
import { createXtermEmulators } from "./emulator";

afterEach(() => { vi.unstubAllGlobals(); });

it("sp4_a_moved_terminal_element_carries_no_scrollbar_stylesheet", () => {
  vi.stubGlobal("matchMedia", () => ({ matches: false, addListener() {}, removeListener() {}, addEventListener() {}, removeEventListener() {} }));
  const host = document.body.appendChild(document.createElement("div"));
  const emulator = createXtermEmulators(undefined, () => ({ activate() {}, dispose() {}, onContextLoss: () => ({ dispose() {} }) }))("t-a");

  emulator.show(host, false);

  expect(host.querySelector(".xterm-screen")).not.toBeNull();
  expect([...host.querySelectorAll("style")].filter((style) => style.textContent?.includes(".xterm-slider"))).toEqual([]);

  emulator.dispose();
  host.remove();
});
