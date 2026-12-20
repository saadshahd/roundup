import { afterEach, expect, it, vi } from "vitest";
import { createFakeApp } from "../testing/fakeApp";
import { connectProject } from "../state/connectedProject";
import { createXtermEmulators } from "./emulator";
import { terminalThemeFor } from "./theme";

afterEach(() => { vi.unstubAllGlobals(); delete document.documentElement.dataset.mode; });

const scheme = (dark: boolean) => {
  // jsdom does not evaluate prefers-color-scheme; the explicit selector resolves the same Tokens.
  document.documentElement.dataset.mode = dark ? "dark" : "light";
  let change: () => void = () => {};

  const query = { matches: dark, addEventListener: (_: string, listener: () => void) => { change = listener; }, removeEventListener: () => { change = () => {}; } };

  vi.stubGlobal("matchMedia", () => query);

  return { switchTo: (next: boolean) => { query.matches = next; document.documentElement.dataset.mode = next ? "dark" : "light"; change(); } };
};

const schemeCalls = (app: ReturnType<typeof createFakeApp>) => app.calls.filter((call) => call.method === "terminal.scheme").map((call) => call.params);

it("x17_connecting_tells_the_daemon_the_scheme_and_each_switch_tells_it_again", async () => {
  const window = scheme(false);
  const app = createFakeApp();

  const light = terminalThemeFor();

  await connectProject(app, { name: "p", path: "/p" }, () => false, () => 0);
  window.switchTo(true);
  const dark = terminalThemeFor();

  expect(schemeCalls(app)).toEqual([
    { scheme: "light", background: light.background, foreground: light.foreground },
    { scheme: "dark", background: dark.background, foreground: dark.foreground },
  ]);
});

it("x17_the_emulator_leaves_a_colour_query_and_da1_to_the_daemon", async () => {
  const emulator = createXtermEmulators(undefined, () => ({ activate() {}, dispose() {}, onContextLoss() { return { dispose() {} }; } }))("t-x17");
  const typed: Uint8Array[] = [];

  emulator.onInput((bytes) => typed.push(bytes));
  await new Promise<void>((resolve) => emulator.write(new TextEncoder().encode("\x1b]10;?\x1b\\\x1b]11;?\x1b\\\x1b[c"), resolve));

  expect(typed).toEqual([]);
  emulator.dispose();
});

it("x21_the_emulator_leaves_the_mode_2031_query_to_the_daemon", async () => {
  const emulator = createXtermEmulators(undefined, () => ({ activate() {}, dispose() {}, onContextLoss() { return { dispose() {} }; } }))("t-x21");
  const typed: string[] = [];

  emulator.onInput((bytes) => typed.push(new TextDecoder().decode(bytes)));
  await new Promise<void>((resolve) => emulator.write(new TextEncoder().encode("\x1b[?2031$p\x1b[?2026$p"), resolve));

  expect(typed).toEqual(["\x1b[?2026;2$y"]);
  emulator.dispose();
});

it("x17_ending_the_connection_stops_following_the_window", async () => {
  const window = scheme(false);
  const app = createFakeApp();
  const connected = await connectProject(app, { name: "p", path: "/p" }, () => false, () => 0);

  connected.stopTerminalScheme();
  window.switchTo(true);

  expect(schemeCalls(app)).toHaveLength(1);
});


it("u6249b_a_refused_scheme_push_is_logged_once_and_not_replayed", async () => {
  const window = scheme(false);
  const app = createFakeApp();
  const warn = vi.spyOn(console, "warn").mockImplementation(() => {});
  let refused = true;

  app.handlers["terminal.scheme"] = () => {
    if (refused) throw new Error("scheme unavailable");

    return null;
  };

  const connected = await connectProject(app, { name: "p", path: "/p" }, () => false, () => 0);
  expect(schemeCalls(app)).toHaveLength(1);
  expect(warn).toHaveBeenCalledTimes(1);
  expect(warn.mock.calls[0]?.[0]).toContain("scheme unavailable");
  refused = false;
  window.switchTo(true);
  expect(schemeCalls(app)).toHaveLength(2);
  expect(warn).toHaveBeenCalledTimes(1);
  connected.stopTerminalScheme();
  window.switchTo(false);
  expect(schemeCalls(app)).toHaveLength(2);
});
