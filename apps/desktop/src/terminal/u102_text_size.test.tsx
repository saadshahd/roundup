import { makeEventListener } from "@solid-primitives/event-listener";
import { cleanup, screen } from "@solidjs/testing-library";
import { createSignal, flush } from "solid-js";
import { afterEach, beforeEach, expect, it, vi, onTestFinished } from "vitest";
import type { DaemonExit } from "../app/seam";
import { info, terminal } from "../testing/nodes";
import { callsTo, mountPane, subscribed } from "./paneHarness";
import { DEFAULT_FONT_SIZE } from "./fontSize";
import { saveAppSettings } from "../settings/preferences";
import { notices } from "../testing/notices";

const savedKey = "roundup:app-settings";

const press = (target: Element, key: string, options: KeyboardEventInit = {}) => {
  const event = new KeyboardEvent("keydown", { bubbles: true, cancelable: true, metaKey: true, key, ...options });
  target.dispatchEvent(event);

  return event;
};

const mount = async (exit: () => DaemonExit | null = () => null) => {
  const mounted = await mountPane([terminal("a"), terminal("b")], [info("t-a"), info("t-b")], 0, exit);
  mounted.connected.rail.select("a");
  await vi.waitFor(() => expect(mounted.app.calls.some((call) => call.method === "terminal.snapshot")).toBe(true));
  await Promise.resolve();
  await Promise.resolve();
  vi.advanceTimersToNextFrame();

  return { ...mounted, emulator: mounted.emulators.get("t-a")!, target: mounted.container.querySelector("[data-terminal]")! };
};

beforeEach(() => {
  localStorage.clear();
  vi.useFakeTimers({ toFake: ["requestAnimationFrame", "cancelAnimationFrame"] });
});

afterEach(() => { cleanup(); vi.useRealTimers(); vi.restoreAllMocks(); localStorage.clear(); });

it.each([
  ["=", false, 1], ["=", true, 1], ["+", false, 1], ["+", true, 1], ["-", false, -1],
])("u102_command_%s_shift_%s_changes_size_by_%s", async (key, shiftKey, delta) => {
  const { emulator, target, app } = await mount();
  const typed = vi.fn();
  onTestFinished(makeEventListener(target, "keydown", typed));
  expect(press(target, key, { shiftKey }).defaultPrevented).toBe(true);
  vi.advanceTimersToNextFrame();
  expect(emulator.fontSize).toBe(DEFAULT_FONT_SIZE + Number(delta));
  expect(typed).not.toHaveBeenCalled();
  expect(callsTo(app, "terminal.write")).toEqual([]);
});

it.each(["=", "+", "-", "0"])("u102_%s_ignores_other_modifier_sets", async (key) => {
  const { emulator, target } = await mount();
  const modifiers: KeyboardEventInit[] = [{ metaKey: false }, { ctrlKey: true }, { altKey: true }];

  if (key === "-" || key === "0") modifiers.push({ shiftKey: true });

  for (const options of modifiers) expect(press(target, key, options).defaultPrevented).toBe(false);
  vi.advanceTimersToNextFrame();
  expect(emulator.fontSize).toBe(DEFAULT_FONT_SIZE);
});

it.each([["=", 21], ["-", 9]])("u102_repeated_%s_stops_at_%s", async (key, bound) => {
  const { emulator, target, app } = await mount();

  for (let index = 0; index < 20; index += 1) press(target, key, { repeat: index > 0 });
  vi.advanceTimersToNextFrame();
  const fits = emulator.fits;
  app.calls.length = 0;
  expect(press(target, key).defaultPrevented).toBe(true);
  vi.advanceTimersToNextFrame();
  expect(emulator.fontSize).toBe(bound);
  expect(emulator.fits).toBe(fits);
  expect(callsTo(app, "terminal.resize")).toEqual([]);
});

it("u102_zero_restores_the_default", async () => {
  await saveAppSettings({ fontSize: 19 });
  const { emulator, target } = await mount();
  press(target, "0");
  vi.advanceTimersToNextFrame();
  expect(emulator.fontSize).toBe(DEFAULT_FONT_SIZE);
});

it("u102_size_is_shared_with_existing_and_later_terminals", async () => {
  const { emulator, target, connected, emulators } = await mount();
  press(target, "=");
  vi.advanceTimersToNextFrame();
  connected.rail.select("b");
  flush();
  expect(emulators.get("t-b")!.fontSize).toBe(DEFAULT_FONT_SIZE + 1);
  press(document.querySelector("[data-terminal='t-b']")!, "=");
  vi.advanceTimersToNextFrame();
  connected.rail.select("a");
  flush();
  expect(emulator.fontSize).toBe(DEFAULT_FONT_SIZE + 2);
});

it.each([true, false])("u102_changed_fit_%s_sends_only_the_required_resize", async (changed) => {
  const { emulator, target, app } = await mount();
  app.calls.length = 0;

  if (changed) emulator.size = { cols: 90, rows: 25 };
  press(target, "=");
  press(target, "=", { repeat: true });
  vi.advanceTimersToNextFrame();
  expect(callsTo(app, "terminal.resize")).toEqual(changed ? [{ id: "t-a", cols: 90, rows: 25 }] : []);
});

it("u102_size_and_window_resize_share_one_frame", async () => {
  const { emulator, target, app } = await mount();
  app.calls.length = 0;
  emulator.size = { cols: 90, rows: 25 };
  press(target, "=");
  window.dispatchEvent(new Event("resize"));
  vi.advanceTimersToNextFrame();
  expect(callsTo(app, "terminal.resize")).toEqual([{ id: "t-a", cols: 90, rows: 25 }]);
});

it("u102_size_keeps_output_and_scrollback_in_the_same_emulator", async () => {
  const { emulator, target, app, emulators } = await mount();
  await subscribed(app, "t-a");
  app.emitOutput("t-a", "first\r\nsecond\r\n");
  emulator.scroll(false);
  const written = [...emulator.written];
  press(target, "=");
  vi.advanceTimersToNextFrame();
  expect(emulators.get("t-a")).toBe(emulator);
  expect(emulator.written).toEqual(written);
  expect(emulator.isAtBottom()).toBe(false);
  expect(emulator.scrollsToBottom).toBe(0);
});

it.each(["outside", "input", "textarea", "editable"])("u102_leaves_%s_focus_alone", async (place) => {
  const { container, emulator } = await mount();
  const field = document.createElement(place === "editable" ? "div" : place === "input" ? "input" : "textarea");

  if (place === "editable") field.setAttribute("contenteditable", "true");
  (place === "outside" ? container : container.querySelector(".pane-screen")!).append(field);
  field.focus();
  expect(press(field, "=").defaultPrevented).toBe(false);
  vi.advanceTimersToNextFrame();
  expect(emulator.fontSize).toBe(DEFAULT_FONT_SIZE);
});

it("u102_daemon_exited_prevents_size_changes", async () => {
  const [exit, setExit] = createSignal<DaemonExit | null>(null);
  const { emulator, target, app } = await mount(exit);
  app.calls.length = 0;
  setExit({ code: 1 });
  flush();
  expect(press(target, "=").defaultPrevented).toBe(false);
  vi.advanceTimersToNextFrame();
  expect(emulator.fontSize).toBe(DEFAULT_FONT_SIZE);
  expect(callsTo(app, "terminal.resize")).toEqual([]);
  expect(localStorage.getItem(savedKey)).toBeNull();
});

it.each([9, 21, 17])(
  "u102_saved_%s_mounts_at_%s", async (saved) => {
    await saveAppSettings({ fontSize: saved });
    expect((await mount()).emulator.fontSize).toBe(saved);
  },
);

it("u102_size_survives_remount", async () => {
  const { target } = await mount();
  press(target, "=");
  vi.advanceTimersToNextFrame();
  cleanup();
  expect((await mount()).emulator.fontSize).toBe(DEFAULT_FONT_SIZE + 1);
});

it("u6249b_storage_failure_keeps_size_and_logs_the_cause_without_showing_it", async () => {
  const { emulator, target } = await mount();
  const failure = new Error("storage full");
  const warn = vi.spyOn(console, "warn").mockImplementation(() => {});
  vi.spyOn(Storage.prototype, "setItem").mockImplementation(() => { throw failure; });
  press(target, "=");
  vi.advanceTimersToNextFrame();
  expect(emulator.fontSize).toBe(DEFAULT_FONT_SIZE + 1);
  await vi.waitFor(() => expect(warn).toHaveBeenCalledWith(expect.stringContaining(failure.message)));
  expect(notices("alert")).toHaveLength(0);
});
