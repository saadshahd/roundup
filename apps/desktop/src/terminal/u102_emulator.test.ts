import * as xtermModule from "@xterm/xterm";
import { LigaturesAddon } from "@xterm/addon-ligatures";
import { FitAddon } from "@xterm/addon-fit";
import type { Terminal } from "@xterm/xterm";
import { afterEach, expect, it, vi } from "vitest";
import { createRoot } from "solid-js";
import { createXtermEmulators } from "./emulator";
import { DEFAULT_FONT_SIZE } from "./fontSize";

afterEach(() => { vi.useRealTimers(); vi.restoreAllMocks(); vi.unstubAllGlobals(); localStorage.clear(); });

it.each([[100, 93, 60], [93, 100, 90], [93, 100, 91], [101, 94, -1], [51, 47, -1]])("u102_rewrap_%s_to_%s_keeps_logical_line_at_row_%s", async (beforeCols, afterCols, row) => {
  const spy = vi.spyOn(xtermModule, "Terminal");

  const emulator = createXtermEmulators(undefined, () => ({
    activate() {}, dispose() {}, onContextLoss() { return { dispose() {} }; },
  }))("t-a");

  const terminal = spy.mock.instances[0];

  if (!terminal) throw new Error("xterm was not created");
  spy.mockRestore();
  terminal.resize(beforeCols, 24);
  const lines = Array.from({ length: 100 }, (_, index) => `${String(index).padStart(3, "0")} ${"x".repeat(190)}`).join("\r\n");
  await new Promise<void>((resolve) => emulator.write(new TextEncoder().encode(lines), resolve));

  if (row >= 0) terminal.scrollToLine(row);

  const top = () => {
    const buffer = terminal.buffer.active;
    let line = buffer.viewportY;

    while (line > 0 && buffer.getLine(line)?.isWrapped) line -= 1;

    return buffer.getLine(line)?.translateToString(true);
  };

  const content = () => {
    const buffer = terminal.buffer.active;
    const lines: string[] = [];

    for (let index = 0; index < buffer.length; index += 1) {
      const line = buffer.getLine(index)!;
      const text = line.translateToString(true);

      if (line.isWrapped && lines.length > 0) lines[lines.length - 1] += text;
      else lines.push(text);
    }

    return lines;
  };

  const before = content();
  expect(before.at(-1)).toHaveLength(194);

  if (row >= 0) expect(top()).toMatch(/^030 /);
  else expect(emulator.isAtBottom()).toBe(true);
  const fitPolicies: (boolean | undefined)[] = [];

  const fit = vi.spyOn(FitAddon.prototype, "fit").mockImplementation(() => {
    fitPolicies.push(terminal.options.reflowCursorLine);
    terminal.resize(afterCols, 24);
  });

  emulator.setFontSize(DEFAULT_FONT_SIZE + 1);
  emulator.fit();

  if (row >= 0) expect(top()).toMatch(/^030 /);
  else expect(emulator.isAtBottom()).toBe(true);
  expect(content()).toEqual(before);
  fit.mockImplementation(() => {
    fitPolicies.push(terminal.options.reflowCursorLine);
    terminal.resize(beforeCols, 24);
  });
  emulator.setFontSize(DEFAULT_FONT_SIZE);
  emulator.fit();
  expect(content()).toEqual(before);

  if (row >= 0) expect(top()).toMatch(/^030 /);
  else expect(emulator.isAtBottom()).toBe(true);
  emulator.fit();
  expect(fitPolicies).toEqual([true, true, false]);
  expect(terminal.options.reflowCursorLine).toBe(false);
  emulator.dispose();
});

it("u102_a_second_chord_before_restoration_keeps_the_reflow_anchor", async () => {
  vi.useFakeTimers({ toFake: ["requestAnimationFrame", "cancelAnimationFrame"] });
  const spy = vi.spyOn(xtermModule, "Terminal");

  const emulator = createXtermEmulators(undefined, () => ({
    activate() {}, dispose() {}, onContextLoss() { return { dispose() {} }; },
  }))("t-a");

  const terminal = spy.mock.instances[0];

  if (!terminal) throw new Error("xterm was not created");
  spy.mockRestore();
  vi.spyOn(terminal, "open").mockImplementation(() => {});
  vi.spyOn(terminal, "element", "get").mockReturnValue(document.createElement("div"));
  vi.spyOn(LigaturesAddon.prototype, "activate").mockImplementation(() => {});
  vi.spyOn(terminal, "registerCharacterJoiner").mockReturnValue(0);
  vi.spyOn(terminal, "focus").mockImplementation(() => {});
  let cols = 100;
  vi.spyOn(FitAddon.prototype, "fit").mockImplementation(() => terminal.resize(cols, 24));
  emulator.show(document.createElement("div"));
  const lines = Array.from({ length: 100 }, (_, index) => `${String(index).padStart(3, "0")} ${"x".repeat(180)}`).join("\r\n");
  await new Promise<void>((resolve) => emulator.write(new TextEncoder().encode(lines), resolve));
  terminal.scrollToLine(60);
  emulator.setFontSize(DEFAULT_FONT_SIZE + 1);
  cols = 93;
  emulator.fit();
  emulator.setFontSize(DEFAULT_FONT_SIZE + 2);
  cols = 87;
  requestAnimationFrame(() => emulator.fit());
  vi.advanceTimersToNextFrame();
  vi.advanceTimersToNextFrame();
  const buffer = terminal.buffer.active;
  expect(buffer.getLine(buffer.viewportY)?.translateToString(true)).toMatch(/^030 /);
  expect(terminal.markers).toHaveLength(0);
  emulator.dispose();
});

it("u6418b_a_fit_that_changes_the_columns_renders_the_rows_before_it_returns", () => {
  vi.useFakeTimers({ toFake: ["requestAnimationFrame", "cancelAnimationFrame"] });
  vi.stubGlobal("matchMedia", () => ({ matches: false, addEventListener() {}, removeEventListener() {}, addListener() {}, removeListener() {} }));
  const spy = vi.spyOn(xtermModule, "Terminal");

  const emulator = createXtermEmulators(undefined, () => ({
    activate() {}, dispose() {}, onContextLoss() { return { dispose() {} }; },
  }))("t-a");

  const terminal = spy.mock.instances[0];

  if (!terminal) throw new Error("xterm was not created");
  spy.mockRestore();
  vi.spyOn(LigaturesAddon.prototype, "activate").mockImplementation(() => {});
  vi.spyOn(terminal, "focus").mockImplementation(() => {});
  let cols = 100;
  vi.spyOn(FitAddon.prototype, "fit").mockImplementation(() => terminal.resize(cols, 24));
  emulator.show(document.body.appendChild(document.createElement("div")));
  // SAFETY: xterm 6.1 keeps its render service on `_core` once opened, which `show` did above.
  const service = (terminal as Terminal & { _core: { _renderService: { refreshRows(a: number, b: number, sync: boolean): void } } })._core._renderService;
  const refresh = vi.spyOn(service, "refreshRows");
  emulator.fit();
  expect(refresh).not.toHaveBeenCalledWith(0, 23, true);
  cols = 90;
  emulator.fit();
  expect(refresh).toHaveBeenCalledWith(0, 23, true);
  emulator.dispose();
});

it("z3788a_osc52_copies_once_and_logs_failure", async () => {
  const { connectFakeProject, callsTo } = await import("./paneHarness");
  const { terminal, info } = await import("../testing/nodes");
  const { createScreens } = await import("./screens");
  const { lazyXtermEmulators } = await import("./lazyEmulator");
  const { app, connected } = await connectFakeProject([terminal("a"), terminal("b")], [info("t-a"), info("t-b")]);
  const screens = createRoot(() => createScreens(connected, lazyXtermEmulators()));
  const emulator = screens.emulatorFor("t-a");
  await emulator.ready;
  const output = () => new Promise<void>(resolve => emulator.write(new TextEncoder().encode("\x1b]52;c;Y2Fmw6kg5LiW55WM\x07after"), resolve));
  await output();
  expect(app.clipboardWrites).toEqual(["café 世界"]);
  app.clipboardWrite = async () => { throw new Error("pasteboard unavailable"); };

  const logged = vi.spyOn(console, "warn").mockImplementation(() => {});

  await output();
  await vi.waitFor(() => expect(logged).toHaveBeenCalledWith(expect.stringContaining("pasteboard unavailable")));
  expect(screens.failure("t-a")).toBeNull();
  expect(screens.failure("t-b")).toBeNull();
  logged.mockRestore();
  app.clipboardWrite = async text => { app.clipboardWrites.push(text); };

  await output();
  expect(app.clipboardWrites).toEqual(["café 世界", "café 世界"]);
  expect(screens.failure("t-a")).toBeNull();
  expect(callsTo(app, "terminal.write")).toEqual([]);
  screens.dispose();
  connected.stopTerminalScheme();
});

it("z3788a_osc52_query_does_not_read_clipboard", async () => {
  const readText = vi.fn(async () => "private clipboard");
  vi.stubGlobal("navigator", { clipboard: { readText } });
  const emulator = createXtermEmulators()("t-a");
  const input: string[] = [];
  emulator.onInput(bytes => input.push(new TextDecoder().decode(bytes)));
  await new Promise<void>(resolve => emulator.write(new TextEncoder().encode("\x1b]52;c;?\x07"), resolve));
  expect(readText).not.toHaveBeenCalled();
  expect(input.join("")).toBe("\x1b]52;c;\x07");
  emulator.dispose();
});

it("z3788a_search_navigates_scrollback_without_input", async () => {
  const spy = vi.spyOn(xtermModule, "Terminal");
  const emulator = createXtermEmulators(undefined, () => ({ activate() {}, dispose() {}, onContextLoss() { return { dispose() {} }; } }))("t-find");
  const terminal = spy.mock.instances[0]!;
  spy.mockRestore();
  const host = document.body.appendChild(document.createElement("div"));
  vi.stubGlobal("matchMedia", () => ({ matches: false, addEventListener() {}, removeEventListener() {}, addListener() {}, removeListener() {} }));
  emulator.show(host);
  const lines = Array.from({ length: 100 }, (_, index) => index === 3 || index === 60 ? `needle ${index}` : `line ${index}`).join("\r\n");
  await new Promise<void>((resolve) => emulator.write(new TextEncoder().encode(lines), resolve));
  const written = vi.spyOn(terminal, "write");
  const at = () => terminal.buffer.active.getLine(terminal.getSelectionPosition()!.start.y)!.translateToString(true);

  expect(emulator.find!("needle")).toBe(true);
  expect(at()).toBe("needle 3");
  expect(emulator.find!("needle")).toBe(true);
  expect(at()).toBe("needle 60");
  expect(emulator.find!("needle", true)).toBe(true);
  expect(at()).toBe("needle 3");
  expect(emulator.find!("absent")).toBe(false);
  expect(emulator.find!("")).toBe(false);
  expect(written).not.toHaveBeenCalled();
  emulator.dispose();
  host.remove();
});
