import { clearMocks, mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import type { InvokeArgs } from "@tauri-apps/api/core";
import { emit } from "@tauri-apps/api/event";
import { cleanup, fireEvent, render, waitFor } from "@solidjs/testing-library";
import { flush } from "solid-js";
import { afterEach, describe, expect, it, vi } from "vitest";
import { setResizeDragging } from "../resize/dragging";
import { saveAppSettings } from "../settings/preferences";
import { ConnectedProjectContext } from "../state/connectedProject";
import { info, terminal } from "../testing/nodes";
import { ToastHost } from "../testing/toastHost";
import { isGpuTerminalEnabled, lazyXtermEmulators } from "./lazyEmulator";
import { createNativeGpuEmulators } from "./nativeEmulator";
import { afterPaint } from "./nativeSurfaceGeometry";
import { parseRgba, themeToPalette, type GpuMousePayload } from "./nativeProtocol";
import { Pane } from "./Pane";
import { connectFakeProject } from "./paneHarness";
import type { Screens } from "./screens";
import type { TerminalTheme } from "./theme";

type RecordedCall = { cmd: string; args: InvokeArgs | undefined };

type MockIpcResponse = void | null | boolean | string | { cols: number; rows: number } | Promise<void>;

const setupMockIpc = (override?: (cmd: string, args: InvokeArgs | undefined) => MockIpcResponse | undefined) => {
  const calls: RecordedCall[] = [];
  let currentSelection = "selected text";

  mockWindows("main");
  mockIPC((cmd, args) => {
    calls.push({ cmd, args });

    if (override) {
      const overridden = override(cmd, args);

      if (overridden !== undefined) return overridden;
    }

    if (cmd === "plugin:gpu-terminal|gpu_terminal_find") return true;

    if (cmd === "plugin:gpu-terminal|gpu_terminal_set_rect") {
      // SAFETY: the emulator always invokes set_rect with a rect argument; the mock reads its size.
      const rect = (args as { rect: { width: number; height: number } }).rect;

      return { cols: Math.max(2, Math.floor(rect.width / 10)), rows: Math.max(1, Math.floor(rect.height / 20)) };
    }

    if (cmd === "plugin:gpu-terminal|gpu_terminal_selection") return currentSelection;

    if (cmd === "plugin:gpu-terminal|gpu_terminal_serialize") return { cols: 80, rows: 24, data: "hello\r\n" };

    if (cmd === "plugin:gpu-terminal|gpu_terminal_turns") {
      return [{ first: 0, last: 2, exit: 0, cwd: "/tmp", command: "ls" }];
    }

    if (cmd === "plugin:gpu-terminal|gpu_terminal_select_turn") {
      currentSelection = "$ ls\nout";

      return currentSelection;
    }

    if (cmd === "plugin:gpu-terminal|gpu_terminal_play_lines") {
      return [{ row: 1, span: 1, command: "just check" }];
    }

    if (cmd === "plugin:gpu-terminal|gpu_terminal_scroll_place") {
      return { line: 12, anchor: "cmd" };
    }

    return null;
  }, { shouldMockEvents: true });

  return {
    calls,
    forCmd: (name: string) => calls.filter(call => call.cmd === `plugin:gpu-terminal|${name}`),
  };
};

const mockRect = (element: HTMLElement, rect: { x: number; y: number; width: number; height: number }) => {
  vi.spyOn(element, "getBoundingClientRect").mockReturnValue({
    ...rect,
    top: rect.y,
    left: rect.x,
    right: rect.x + rect.width,
    bottom: rect.y + rect.height,
    toJSON: () => rect,
  });
};

const nextFrame = () => new Promise<void>(resolve => requestAnimationFrame(() => resolve()));

const settle = () => new Promise<void>(resolve => setTimeout(resolve, 0));

afterEach(async () => {
  setResizeDragging(false);
  cleanup();
  await afterPaint();
  await settle();
  clearMocks();
  delete window.__ROUNDUP_GPU_TERMINAL__;
  localStorage.clear();
  sessionStorage.clear();
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

describe("gpuTerminal runtime flag", () => {
  it("gt8_defaults_off: defaults off and enables via window global or localStorage", () => {
    expect(isGpuTerminalEnabled()).toBe(false);

    window.__ROUNDUP_GPU_TERMINAL__ = true;
    expect(isGpuTerminalEnabled()).toBe(true);
    delete window.__ROUNDUP_GPU_TERMINAL__;

    localStorage.setItem("roundup.gpuTerminal", "1");
    expect(isGpuTerminalEnabled()).toBe(true);
  });

  it("gt8_flag_loads_native: lazyXtermEmulators loads NativeEmulator when flag is enabled", async () => {
    const ipc = setupMockIpc();

    window.__ROUNDUP_GPU_TERMINAL__ = true;
    const host = document.createElement("div");

    document.body.append(host);
    mockRect(host, { x: 10, y: 20, width: 640, height: 480 });

    const emulator = lazyXtermEmulators()("t-flag");

    emulator.show(host, false);
    await emulator.ready;

    await waitFor(() => expect(ipc.forCmd("gpu_terminal_attach")).toHaveLength(1));
    await waitFor(() => expect(host.dataset.gpuTerminal).toBe("true"));
    emulator.dispose();
    host.remove();
  });
});

describe("NativeEmulator contract and events", () => {
  it("gt8_theme: parses CSS colors and converts TerminalTheme into ThemePalette", () => {
    const fallback = { r: 1, g: 2, b: 3, a: 255 };

    expect(parseRgba("#abc", fallback)).toEqual({ r: 170, g: 187, b: 204, a: 255 });
    expect(parseRgba("#112233", fallback)).toEqual({ r: 17, g: 34, b: 51, a: 255 });
    expect(parseRgba("#11223380", fallback)).toEqual({ r: 17, g: 34, b: 51, a: 128 });
    expect(parseRgba("rgba(10, 20, 30, 0.5)", fallback)).toEqual({ r: 10, g: 20, b: 30, a: 128 });
    expect(parseRgba("", fallback)).toEqual(fallback);

    const theme: TerminalTheme = {
      background: "#101214",
      foreground: "#f0f2f4",
      cursor: "#ff0000",
      selectionBackground: "#224466",
      selectionForeground: "#ffffff",
      black: "#000000",
      red: "#aa0000",
      green: "#00aa00",
      yellow: "#aaaa00",
      blue: "#0000aa",
      magenta: "#aa00aa",
      cyan: "#00aaaa",
      white: "#aaaaaa",
      brightBlack: "#555555",
      brightRed: "#ff5555",
      brightGreen: "#55ff55",
      brightYellow: "#ffff55",
      brightBlue: "#5555ff",
      brightMagenta: "#ff55ff",
      brightCyan: "#55ffff",
      brightWhite: "#ffffff",
    };

    const palette = themeToPalette(theme);

    expect(palette.bg).toEqual({ r: 16, g: 18, b: 20, a: 255 });
    expect(palette.fg).toEqual({ r: 240, g: 242, b: 244, a: 255 });
    expect(palette.selectionBg).toEqual({ r: 34, g: 68, b: 102, a: 255 });
    expect(palette.selectionFg).toEqual({ r: 255, g: 255, b: 255, a: 255 });
    expect(palette.ansi).toHaveLength(16);
    expect(palette.ansi[15]).toEqual({ r: 255, g: 255, b: 255, a: 255 });
  });

  it("gt8_contract: implements write, resize, font, theme, find, selection, serialize, turns, playLines, scroll, park, and dispose", async () => {
    const ipc = setupMockIpc();
    const host = document.createElement("div");

    document.body.append(host);
    mockRect(host, { x: 40, y: 60, width: 800, height: 400 });

    const emulator = createNativeGpuEmulators()("t-1");

    await emulator.ready;

    const inputs: [Uint8Array, boolean | undefined][] = [];
    const links: unknown[] = [];
    const rowsEvents: unknown[] = [];
    let frames = 0;
    let scrolls = 0;

    emulator.onInput((bytes, userInput) => inputs.push([bytes, userInput]));
    emulator.onLink((printed) => links.push(printed));
    emulator.onFrame?.(() => { frames += 1; });
    emulator.onRows?.((rows) => rowsEvents.push(rows));
    emulator.onScroll(() => { scrolls += 1; });

    emulator.show(host, true);
    expect(host.dataset.gpuTerminal).toBeUndefined();
    await settle();
    expect(host.dataset.gpuTerminal).toBe("true");
    expect(ipc.forCmd("gpu_terminal_attach")).toHaveLength(1);
    expect(ipc.forCmd("gpu_terminal_set_theme")).toHaveLength(1);
    expect(ipc.forCmd("gpu_terminal_set_font")).toHaveLength(1);

    const parsed = vi.fn();

    emulator.write(new Uint8Array([65, 66]), parsed);
    await waitFor(() => expect(parsed).toHaveBeenCalledOnce());
    expect(ipc.forCmd("gpu_terminal_write")[0]?.args).toEqual({ terminalId: "t-1", bytes: [65, 66] });

    emulator.setSize({ cols: 100, rows: 30 });
    await settle();
    expect(ipc.forCmd("gpu_terminal_resize").map(call => call.args)).toContainEqual({ terminalId: "t-1", cols: 100, rows: 30 });

    emulator.setFontSize(16);
    await settle();
    expect(ipc.forCmd("gpu_terminal_set_font").at(-1)?.args).toMatchObject({ terminalId: "t-1", size: 16 });

    await saveAppSettings({ mode: "dark" });
    await waitFor(() => expect(ipc.forCmd("gpu_terminal_set_theme").length).toBeGreaterThanOrEqual(2));

    expect(emulator.find?.("needle", false)).toBe(true);
    await waitFor(() => expect(ipc.forCmd("gpu_terminal_find")).toHaveLength(1));
    expect(ipc.forCmd("gpu_terminal_find")[0]?.args).toEqual({ terminalId: "t-1", query: "needle", backwards: false });
    expect(emulator.find?.("", false)).toBe(false);

    emulator.selection();
    await waitFor(() => expect(emulator.selection()).toBe("selected text"));

    emulator.serialize?.();
    await waitFor(() => expect(emulator.serialize?.()).toEqual({ cols: 80, rows: 24, data: "hello\r\n" }));

    emulator.turns();
    await waitFor(() => expect(emulator.turns()).toEqual([{ first: 0, last: 2, exit: 0, cwd: "/tmp", command: "ls" }]));

    emulator.selectTurn(0, false);
    await waitFor(() => expect(ipc.forCmd("gpu_terminal_select_turn")).toHaveLength(1));
    expect(ipc.forCmd("gpu_terminal_select_turn")[0]?.args).toEqual({ terminalId: "t-1", index: 0, extend: false });
    await waitFor(() => expect(emulator.selection()).toBe("$ ls\nout"));

    emulator.playLines?.(["just check"]);
    await waitFor(() => expect(emulator.playLines?.(["just check"])).toEqual([{ row: 1, span: 1, command: "just check" }]));

    emulator.setPictures?.({ p1: "/tmp/pic.png" });
    await settle();
    expect(ipc.forCmd("gpu_terminal_set_pictures")[0]?.args).toEqual({
      terminalId: "t-1",
      pictures: { p1: "/tmp/pic.png" },
    });

    emulator.paste("hello paste");
    await settle();
    expect(ipc.forCmd("gpu_terminal_paste")[0]?.args).toEqual({ terminalId: "t-1", text: "hello paste" });

    emulator.restoreScroll?.({ line: 12, anchor: "cmd" });
    await settle();
    expect(ipc.forCmd("gpu_terminal_restore_scroll")[0]?.args).toEqual({
      terminalId: "t-1",
      place: { line: 12, anchor: "cmd" },
    });

    emulator.reset();
    await settle();
    expect(ipc.forCmd("gpu_terminal_reset")[0]?.args).toEqual({ terminalId: "t-1" });

    await emit("gpu-terminal:input", { terminalId: "t-1", bytes: [120], userInput: true });
    await emit("gpu-terminal:link", { terminalId: "t-1", kind: "url", url: "https://example.com" });
    await emit("gpu-terminal:frame", { terminalId: "t-1" });
    await emit("gpu-terminal:rows", { terminalId: "t-1", height: 18, count: 30, cursor: 5, cellWidth: 8 });
    await emit("gpu-terminal:scroll", { terminalId: "t-1", isAtBottom: false, line: 12, anchor: "cmd", visibleRows: 30, totalRows: 120 });

    const focusCallsBefore = ipc.forCmd("gpu_terminal_focus").length;

    await emit("gpu-terminal:focus", { terminalId: "t-1", focused: false });
    await emit("gpu-terminal:focus", { terminalId: "t-1", focused: true });
    expect(ipc.forCmd("gpu_terminal_focus")).toHaveLength(focusCallsBefore);

    expect(inputs).toEqual([[new Uint8Array([120]), true]]);
    expect(links).toEqual([{ kind: "url", url: "https://example.com" }]);
    expect(frames).toBeGreaterThanOrEqual(2);
    expect(rowsEvents).toEqual([{ height: 18, count: 30, cursor: 5 }]);
    expect(scrolls).toBe(1);
    expect(emulator.isAtBottom()).toBe(false);
    expect(emulator.scrollPlace?.()).toEqual({ line: 12, anchor: "cmd" });
    expect(emulator.scrollRange?.()).toEqual({ visibleRows: 30, totalRows: 120 });

    emulator.scrollToBottom();
    await settle();
    expect(emulator.isAtBottom()).toBe(true);
    expect(ipc.forCmd("gpu_terminal_scroll_to_bottom")).toHaveLength(1);

    emulator.park?.();
    await afterPaint();
    await settle();
    expect(host.dataset.gpuTerminal).toBeUndefined();
    expect(ipc.forCmd("gpu_terminal_set_rect").at(-1)?.args).toMatchObject({ terminalId: "t-1", visible: false });

    emulator.dispose();
    await settle();
    expect(ipc.forCmd("gpu_terminal_detach")).toHaveLength(1);
    host.remove();
  });
});

describe("NativeEmulator release while the window draws no frames", () => {
  it("u8892h_a_terminal_disposed_while_the_window_is_hidden_detaches_without_a_frame", async () => {
    const ipc = setupMockIpc();
    const host = document.createElement("div");

    document.body.append(host);
    mockRect(host, { x: 40, y: 60, width: 800, height: 400 });

    const emulator = createNativeGpuEmulators()("t-1");

    await emulator.ready;
    emulator.show(host, true);
    await settle();
    vi.stubGlobal("requestAnimationFrame", () => 0);
    Object.defineProperty(document, "visibilityState", { configurable: true, value: "hidden" });
    emulator.dispose();
    await Promise.resolve();
    vi.unstubAllGlobals();
    Object.defineProperty(document, "visibilityState", { configurable: true, value: "visible" });
    expect(ipc.forCmd("gpu_terminal_detach").map(c => c.args)).toEqual([{ terminalId: "t-1" }]);
  });
});

describe("NativeEmulator geometry sync and Pane integration", () => {
  it("gt3_geometry: coalesces resize bursts, tracks DPR and layoutMoving, and hides behind overlays", async () => {
    const ipc = setupMockIpc();

    vi.stubGlobal("devicePixelRatio", 2);
    vi.stubGlobal("matchMedia", () => ({ matches: false, addListener() {}, removeListener() {}, addEventListener() {}, removeEventListener() {} }));

    const { connected } = await connectFakeProject([terminal("a")], [info("t-a")]);
    const factory = createNativeGpuEmulators();
    let screens!: Screens;

    const { container } = render(() => (
      <ToastHost>
        <ConnectedProjectContext value={connected}>
          <Pane screensRef={value => { screens = value; }} createEmulator={factory} />
        </ConnectedProjectContext>
      </ToastHost>
    ));

    const host = container.querySelector<HTMLElement>(".pane-screen");

    if (!host) throw new Error("expected .pane-screen");

    let currentRect = { x: 200, y: 38, width: 800, height: 600 };

    vi.spyOn(host, "getBoundingClientRect").mockImplementation(() => ({
      ...currentRect,
      top: currentRect.y,
      left: currentRect.x,
      right: currentRect.x + currentRect.width,
      bottom: currentRect.y + currentRect.height,
      toJSON: () => currentRect,
    }));

    connected.rail.select("a");
    flush();

    await waitFor(() => expect(host.dataset.gpuTerminal).toBe("true"));
    await settle();
    expect(ipc.forCmd("gpu_terminal_set_rect").at(-1)?.args).toEqual({
      terminalId: "t-a",
      rect: { x: 200, y: 38, width: 800, height: 600 },
      dpr: 2,
      visible: true,
    });

    const beforeBurst = ipc.forCmd("gpu_terminal_set_rect").length;

    currentRect = { x: 200, y: 38, width: 760, height: 600 };
    window.dispatchEvent(new Event("resize"));
    currentRect = { x: 200, y: 38, width: 720, height: 600 };
    window.dispatchEvent(new Event("resize"));
    await nextFrame();
    await nextFrame();

    const afterBurst = ipc.forCmd("gpu_terminal_set_rect").slice(beforeBurst);

    expect(afterBurst).toHaveLength(1);
    expect(afterBurst[0]?.args).toEqual({
      terminalId: "t-a",
      rect: { x: 200, y: 38, width: 720, height: 600 },
      dpr: 2,
      visible: true,
    });

    setResizeDragging(true);
    flush();
    currentRect = { x: 240, y: 38, width: 680, height: 600 };
    await nextFrame();
    await nextFrame();
    expect(ipc.forCmd("gpu_terminal_set_rect").at(-1)?.args).toMatchObject({
      rect: { x: 240, y: 38, width: 680, height: 600 },
      visible: true,
    });
    setResizeDragging(false);
    flush();

    connected.showView("changes");
    flush();
    await nextFrame();
    await waitFor(() => expect(ipc.forCmd("gpu_terminal_set_rect").at(-1)?.args).toMatchObject({ visible: false }));

    connected.hideView("changes");
    flush();
    await nextFrame();
    await waitFor(() => expect(ipc.forCmd("gpu_terminal_set_rect").at(-1)?.args).toMatchObject({ visible: true }));

    connected.showView("map");
    flush();
    await nextFrame();
    await waitFor(() => expect(ipc.forCmd("gpu_terminal_set_rect").at(-1)?.args).toMatchObject({ visible: false }));

    connected.hideView("map");
    flush();
    await nextFrame();
    await waitFor(() => expect(ipc.forCmd("gpu_terminal_set_rect").at(-1)?.args).toMatchObject({ visible: true }));

    connected.rail.select(null);
    flush();
    await waitFor(() => expect(host.dataset.gpuTerminal).toBeUndefined());
    await waitFor(() => expect(ipc.forCmd("gpu_terminal_set_rect").at(-1)?.args).toMatchObject({ visible: false }));
    expect(screens).toBeDefined();
  });

  it("gt3_refit: refits the grid from the engine's set_rect proposal, deferring while the layout moves", async () => {
    const ipc = setupMockIpc();
    const host = document.createElement("div");

    document.body.append(host);

    let rect = { x: 0, y: 0, width: 800, height: 600 };

    mockRect(host, rect);

    const emulator = createNativeGpuEmulators()("t-fit");
    const resizes: unknown[] = [];

    await emulator.ready;
    emulator.onResize?.((size) => resizes.push(size));

    emulator.show(host, false);
    await waitFor(() => expect(ipc.forCmd("gpu_terminal_set_rect").length).toBeGreaterThan(0));

    await waitFor(() => expect(resizes).toEqual([{ cols: 80, rows: 30 }]));

    rect = { x: 0, y: 0, width: 1000, height: 600 };
    mockRect(host, rect);
    window.dispatchEvent(new Event("resize"));
    await nextFrame();
    await nextFrame();
    await waitFor(() => expect(resizes.at(-1)).toEqual({ cols: 100, rows: 30 }));

    setResizeDragging(true);
    flush();
    const movingResizes = resizes.length;

    rect = { x: 0, y: 0, width: 680, height: 600 };
    mockRect(host, rect);
    window.dispatchEvent(new Event("resize"));
    await nextFrame();
    await nextFrame();
    expect(ipc.forCmd("gpu_terminal_set_rect").at(-1)?.args).toMatchObject({ rect, visible: true });
    expect(resizes.length).toBe(movingResizes);

    setResizeDragging(false);
    flush();
    emulator.fit?.();
    await waitFor(() => expect(resizes.at(-1)).toEqual({ cols: 68, rows: 30 }));

    emulator.dispose();
    host.remove();
  });

  it("gt3_pointer: forwards pointer and wheel over the hole to gpu_terminal_mouse", async () => {
    const ipc = setupMockIpc();
    const host = document.createElement("div");

    document.body.append(host);
    mockRect(host, { x: 100, y: 50, width: 600, height: 400 });

    const emulator = createNativeGpuEmulators()("t-mouse");

    await emulator.ready;
    emulator.show(host, false);
    await settle();

    const surface = host.querySelector<HTMLElement>(".gpu-terminal-surface");

    if (!surface) throw new Error("expected .gpu-terminal-surface");

    mockRect(surface, { x: 100, y: 50, width: 600, height: 400 });

    const down = new PointerEvent("pointerdown", { clientX: 130, clientY: 90, button: 0, buttons: 1, detail: 1, bubbles: true });

    surface.dispatchEvent(down);
    surface.dispatchEvent(new PointerEvent("pointermove", { clientX: 150, clientY: 110, button: -1, buttons: 1, bubbles: true }));
    await nextFrame();
    surface.dispatchEvent(new PointerEvent("pointerup", { clientX: 150, clientY: 110, button: 0, buttons: 0, bubbles: true }));

    const wheel = new WheelEvent("wheel", { clientX: 150, clientY: 110, deltaX: 0, deltaY: 24, deltaMode: 0, bubbles: true, cancelable: true });

    surface.dispatchEvent(wheel);

    await settle();

    // SAFETY: `gpu_terminal_mouse` always sends `{ mouse: GpuMousePayload }`.
    const mousePayloads = () => ipc.forCmd("gpu_terminal_mouse").map(call => (call.args as { mouse: GpuMousePayload }).mouse);
    const mouse = mousePayloads();

    expect(mouse).toContainEqual(expect.objectContaining({
      terminalId: "t-mouse", action: "down", x: 30, y: 40, button: 0, clickCount: 1, shift: false, command: false,
    }));
    expect(mouse).toContainEqual(expect.objectContaining({ action: "move", x: 50, y: 60, button: 0 }));
    expect(mouse).toContainEqual(expect.objectContaining({ action: "up", x: 50, y: 60, button: 0 }));
    expect(mouse).toContainEqual(expect.objectContaining({ action: "scroll", x: 50, y: 60, deltaY: 24, precise: true, deltaMode: 0 }));
    expect(wheel.defaultPrevented).toBe(true);

    surface.dispatchEvent(new WheelEvent("wheel", { clientX: 150, clientY: 110, deltaX: 0, deltaY: -3, deltaMode: 1, bubbles: true, cancelable: true }));
    surface.dispatchEvent(new WheelEvent("wheel", { clientX: 150, clientY: 110, deltaX: 0, deltaY: -1, deltaMode: 2, bubbles: true, cancelable: true }));
    await settle();

    const scrollModes = mousePayloads()
      .filter(m => m.action === "scroll")
      .map(m => ({ deltaY: m.deltaY, precise: m.precise, deltaMode: m.deltaMode }));

    expect(scrollModes).toEqual([
      { deltaY: 24, precise: true, deltaMode: 0 },
      { deltaY: -3, precise: false, deltaMode: 1 },
      { deltaY: -1, precise: false, deltaMode: 2 },
    ]);

    const hostElement = host.querySelector<HTMLElement>(".gpu-terminal-host");

    if (!hostElement) throw new Error("expected .gpu-terminal-host");

    const beforeInset = ipc.forCmd("gpu_terminal_mouse").length;

    hostElement.dispatchEvent(new PointerEvent("pointerdown", { clientX: 130, clientY: 10, button: 0, bubbles: false }));
    hostElement.dispatchEvent(new WheelEvent("wheel", { clientX: 130, clientY: 10, deltaY: 12, bubbles: false, cancelable: true }));
    await settle();
    expect(ipc.forCmd("gpu_terminal_mouse")).toHaveLength(beforeInset);

    emulator.dispose();
    host.remove();
  });

  it("gt3_focus_handoff: keeps focus and delivers userInput when WKWebView blurs sentinel to GpuSurfaceView, and unfocuses when focus moves inside the webview", async () => {
    const ipc = setupMockIpc();

    vi.stubGlobal("matchMedia", () => ({ matches: false, addListener() {}, removeListener() {}, addEventListener() {}, removeEventListener() {} }));

    const { app, connected } = await connectFakeProject([terminal("a")], [info("t-a")]);
    const factory = createNativeGpuEmulators();

    const { container } = render(() => (
      <ToastHost>
        <ConnectedProjectContext value={connected}>
          <Pane createEmulator={factory} />
        </ConnectedProjectContext>
      </ToastHost>
    ));

    const host = container.querySelector<HTMLElement>(".pane-screen");

    if (!host) throw new Error("expected .pane-screen");

    mockRect(host, { x: 0, y: 0, width: 800, height: 600 });

    connected.rail.select("a");
    flush();

    const sentinel = await waitFor(() => {
      const found = container.querySelector<HTMLElement>(".gpu-terminal-sentinel");

      if (!found) throw new Error("expected .gpu-terminal-sentinel");

      return found;
    });

    await waitFor(() => expect(ipc.forCmd("gpu_terminal_focus").at(-1)?.args).toEqual({ terminalId: "t-a", focused: true }));
    const focusCountAfterFocus = ipc.forCmd("gpu_terminal_focus").length;

    sentinel.dispatchEvent(new FocusEvent("blur", { relatedTarget: null, bubbles: false }));
    sentinel.dispatchEvent(new FocusEvent("focusout", { relatedTarget: null, bubbles: true }));
    await settle();

    expect(ipc.forCmd("gpu_terminal_focus")).toHaveLength(focusCountAfterFocus);

    await emit("gpu-terminal:input", { terminalId: "t-a", bytes: [104, 105], userInput: true });
    await waitFor(() => expect(app.calls.filter(call => call.method === "terminal.write")).toEqual([
      { method: "terminal.write", params: { id: "t-a", data: "aGk=" } },
    ]));

    const externalInput = document.createElement("input");

    container.append(externalInput);
    externalInput.focus();
    await waitFor(() => expect(ipc.forCmd("gpu_terminal_focus").at(-1)?.args).toEqual({ terminalId: "t-a", focused: false }));
  });

  it("gt3_prepare: subtracts pane padding, top inset, and engine framing padding in prepare(), and omits pane top inset for bubbles", async () => {
    setupMockIpc();

    const paneHost = document.createElement("div");

    paneHost.className = "pane-screen";
    paneHost.style.paddingLeft = "8px";
    paneHost.style.paddingRight = "8px";
    Object.defineProperty(paneHost, "clientWidth", { value: 800, configurable: true });
    Object.defineProperty(paneHost, "clientHeight", { value: 600, configurable: true });
    document.body.append(paneHost);

    const bubbleHost = document.createElement("div");

    bubbleHost.className = "bubble-body";
    Object.defineProperty(bubbleHost, "clientWidth", { value: 800, configurable: true });
    Object.defineProperty(bubbleHost, "clientHeight", { value: 600, configurable: true });
    document.body.append(bubbleHost);

    const paneEmulator = createNativeGpuEmulators()("t-prep-pane");
    const bubbleEmulator = createNativeGpuEmulators()("t-prep-bubble");
    const preparePane = paneEmulator.prepare;
    const prepareBubble = bubbleEmulator.prepare;

    if (!preparePane || !prepareBubble) throw new Error("expected prepare()");

    const paneSize = await preparePane(paneHost);
    const bubbleSize = await prepareBubble(bubbleHost);

    expect(bubbleSize.cols).toBeGreaterThan(paneSize.cols);
    expect(bubbleSize.rows).toBeGreaterThan(paneSize.rows);

    paneEmulator.dispose();
    bubbleEmulator.dispose();
    paneHost.remove();
    bubbleHost.remove();
  });

  it("gt8_rail_switch: preserves host transparent-hole flag across rail switches and serializes reset before write", async () => {
    const order: string[] = [];
    let releaseReset!: () => void;

    mockWindows("main");
    mockIPC((cmd, args) => {
      if (cmd === "plugin:gpu-terminal|gpu_terminal_reset") {
        order.push("reset:start");

        return new Promise<null>(resolve => {
          releaseReset = () => { order.push("reset:end"); resolve(null); };
        });
      }

      if (cmd === "plugin:gpu-terminal|gpu_terminal_write") order.push("write");

      if (cmd === "plugin:gpu-terminal|gpu_terminal_set_rect") {
        // SAFETY: `gpu_terminal_set_rect` always passes `{ rect: { width, height } }`.
        const rect = (args as { rect: { width: number; height: number } }).rect;

        return { cols: Math.max(2, Math.floor(rect.width / 10)), rows: Math.max(1, Math.floor(rect.height / 20)) };
      }

      return null;
    }, { shouldMockEvents: true });

    const host = document.createElement("div");

    document.body.append(host);
    mockRect(host, { x: 0, y: 0, width: 800, height: 600 });

    const factory = createNativeGpuEmulators();
    const first = factory("t-1");
    const second = factory("t-2");

    await Promise.all([first.ready, second.ready]);
    first.show(host, false);
    first.park?.();
    second.show(host, false);
    await waitFor(() => expect(host.dataset.gpuTerminal).toBe("true"));

    first.dispose();
    expect(host.dataset.gpuTerminal).toBe("true");

    second.reset();
    second.write(new Uint8Array([65]));
    await waitFor(() => expect(order).toEqual(["reset:start"]));
    releaseReset();
    await waitFor(() => expect(order).toEqual(["reset:start", "reset:end", "write"]));

    second.dispose();
    host.remove();
  });

  it("gt3_resize: debounces continuous non-moving window resize proposals until resize settles", async () => {
    const ipc = setupMockIpc();
    const host = document.createElement("div");

    document.body.append(host);
    mockRect(host, { x: 0, y: 0, width: 800, height: 600 });

    const emulator = createNativeGpuEmulators()("t-debounce");
    const resizes: { cols: number; rows: number }[] = [];

    await emulator.ready;
    emulator.onResize?.(size => resizes.push(size));
    emulator.show(host, false);
    await waitFor(() => expect(resizes).toEqual([{ cols: 80, rows: 30 }]));

    const afterInitial = ipc.forCmd("gpu_terminal_resize").length;

    for (const width of [760, 720, 680]) {
      mockRect(host, { x: 0, y: 0, width, height: 600 });
      window.dispatchEvent(new Event("resize"));
      await nextFrame();
    }

    expect(ipc.forCmd("gpu_terminal_resize")).toHaveLength(afterInitial);

    await waitFor(() => expect(resizes.at(-1)).toEqual({ cols: 68, rows: 30 }));
    expect(ipc.forCmd("gpu_terminal_resize")).toHaveLength(afterInitial + 1);

    emulator.dispose();
    host.remove();
  });

  it("gt3_bubble_focus: re-sends gpu_terminal_focus when a focused bubble surface transitions from hidden to visible", async () => {
    const ipc = setupMockIpc();
    const bubble = document.createElement("section");

    bubble.className = "bubble";
    bubble.hidden = true;
    const body = document.createElement("div");

    body.className = "bubble-body";
    bubble.append(body);
    document.body.append(bubble);
    mockRect(body, { x: 40, y: 80, width: 640, height: 420 });

    const emulator = createNativeGpuEmulators()("t-bubble");

    await emulator.ready;
    emulator.show(body, false);
    await settle();
    expect(body.dataset.gpuTerminal).toBeUndefined();
    expect(ipc.forCmd("gpu_terminal_set_rect").at(-1)?.args).toMatchObject({ terminalId: "t-bubble", visible: false });

    emulator.focus();
    await settle();
    expect(ipc.forCmd("gpu_terminal_focus")).toHaveLength(0);

    bubble.hidden = false;
    await nextFrame();
    await waitFor(() => expect(ipc.forCmd("gpu_terminal_set_rect").at(-1)?.args).toMatchObject({ terminalId: "t-bubble", visible: true }));
    await waitFor(() => expect(ipc.forCmd("gpu_terminal_focus").at(-1)?.args).toEqual({ terminalId: "t-bubble", focused: true }));
    expect(body.dataset.gpuTerminal).toBe("true");

    emulator.dispose();
    bubble.remove();
  });

  it("gt4_chords: supports Pane focus target and registerKeys chords (Cmd+F, Cmd+=, Cmd+0) in transparent-hole mode", async () => {
    const ipc = setupMockIpc();

    vi.stubGlobal("matchMedia", () => ({ matches: false, addListener() {}, removeListener() {}, addEventListener() {}, removeEventListener() {} }));

    const { connected } = await connectFakeProject([terminal("a")], [info("t-a")]);
    const factory = createNativeGpuEmulators();

    const { container } = render(() => (
      <ToastHost>
        <ConnectedProjectContext value={connected}>
          <Pane createEmulator={factory} />
        </ConnectedProjectContext>
      </ToastHost>
    ));

    connected.rail.select("a");
    flush();

    const sentinel = await waitFor(() => {
      const found = container.querySelector<HTMLElement>(".pane-screen [tabindex]");

      if (!found) throw new Error("expected focusable sentinel");

      return found;
    });

    sentinel.focus();
    expect(document.activeElement).toBe(sentinel);

    const findEvent = new KeyboardEvent("keydown", { key: "f", code: "KeyF", metaKey: true, bubbles: true, cancelable: true });

    sentinel.dispatchEvent(findEvent);
    flush();
    expect(findEvent.defaultPrevented).toBe(true);

    const findInput = await waitFor(() => {
      const found = container.querySelector<HTMLInputElement>('input[aria-label="Find in Terminal"]');

      if (!found) throw new Error("expected Find input");

      return found;
    });

    fireEvent.input(findInput, { target: { value: "hello" } });
    flush();
    await waitFor(() => expect(ipc.forCmd("gpu_terminal_find")).toHaveLength(1));

    const escEvent = new KeyboardEvent("keydown", { key: "Escape", code: "Escape", bubbles: true, cancelable: true });

    findInput.dispatchEvent(escEvent);
    flush();
    await waitFor(() => expect(container.querySelector('input[aria-label="Find in Terminal"]')).toBeNull());
    expect(document.activeElement).toBe(sentinel);

    const beforeFont = ipc.forCmd("gpu_terminal_set_font").length;
    const growEvent = new KeyboardEvent("keydown", { key: "=", code: "Equal", metaKey: true, bubbles: true, cancelable: true });

    sentinel.dispatchEvent(growEvent);
    flush();
    expect(growEvent.defaultPrevented).toBe(true);
    await waitFor(() => expect(ipc.forCmd("gpu_terminal_set_font").length).toBeGreaterThan(beforeFont));

    await emit("gpu-terminal:app-chord", {
      terminalId: "t-a",
      key: "f",
      code: "KeyF",
      shift: false,
      ctrl: false,
      alt: false,
      meta: true,
    });
    flush();
    await waitFor(() => expect(container.querySelector('input[aria-label="Find in Terminal"]')).not.toBeNull());
  });

  it("gt19_sustained_scroll_coalesces_wheel_play_lines_and_prioritizes_hide", async () => {
    const releaseScrolls: (() => void)[] = [];
    const releasePlayLines: (() => void)[] = [];
    const releaseWrites: (() => void)[] = [];
    let gateMouse = false;
    let gatePlayLines = false;
    let gateWrite = false;

    const ipc = setupMockIpc((cmd) => {
      if (cmd === "plugin:gpu-terminal|gpu_terminal_mouse" && gateMouse) {
        return new Promise<void>(resolve => { releaseScrolls.push(resolve); });
      }

      if (cmd === "plugin:gpu-terminal|gpu_terminal_play_lines" && gatePlayLines) {
        return new Promise<void>(resolve => { releasePlayLines.push(resolve); });
      }

      if (cmd === "plugin:gpu-terminal|gpu_terminal_write" && gateWrite) {
        return new Promise<void>(resolve => { releaseWrites.push(resolve); });
      }

      return undefined;
    });

    const host = document.createElement("div");

    document.body.append(host);
    mockRect(host, { x: 0, y: 0, width: 800, height: 600 });

    const emulator = createNativeGpuEmulators()("t-scroll-burst");

    await emulator.ready;
    emulator.show(host, false);
    await settle();

    const surface = host.querySelector<HTMLElement>(".gpu-terminal-surface");

    if (!surface) throw new Error("expected .gpu-terminal-surface");

    mockRect(surface, { x: 0, y: 0, width: 800, height: 600 });

    const printed = ["just check"];

    emulator.onFrame?.(() => { emulator.playLines?.(printed); });

    gateMouse = true;
    gatePlayLines = true;

    for (let i = 0; i < 1000; i += 1) {
      surface.dispatchEvent(new WheelEvent("wheel", { clientX: 100, clientY: 100, deltaX: 0, deltaY: -6, deltaMode: 0, bubbles: true, cancelable: true }));
    }

    for (let i = 0; i < 200; i += 1) {
      await emit("gpu-terminal:frame", { terminalId: "t-scroll-burst" });
    }

    gateMouse = false;
    gatePlayLines = false;

    const releaseAll = (queue: (() => void)[]) => {
      for (const resolve of queue.splice(0)) resolve();
    };

    releaseAll(releaseScrolls);
    releaseAll(releasePlayLines);
    await settle();

    // SAFETY: `gpu_terminal_mouse` always sends `{ mouse: GpuMousePayload }`.
    const scrollPayloads = () => ipc.forCmd("gpu_terminal_mouse")
      .map(call => (call.args as { mouse: GpuMousePayload }).mouse)
      .filter(mouse => mouse.action === "scroll");

    const burstScrolls = scrollPayloads();

    expect(burstScrolls.length).toBeLessThanOrEqual(2);
    expect(burstScrolls.reduce((sum, m) => sum + (m.deltaY ?? 0), 0)).toBe(-6000);
    expect(ipc.forCmd("gpu_terminal_play_lines").length).toBeLessThanOrEqual(2);

    const beforeReversal = burstScrolls.length;

    gateMouse = true;
    surface.dispatchEvent(new WheelEvent("wheel", { clientX: 100, clientY: 100, deltaX: 0, deltaY: 10, deltaMode: 0, bubbles: true, cancelable: true }));
    surface.dispatchEvent(new WheelEvent("wheel", { clientX: 100, clientY: 100, deltaX: 0, deltaY: 12, deltaMode: 0, bubbles: true, cancelable: true }));
    surface.dispatchEvent(new WheelEvent("wheel", { clientX: 100, clientY: 100, deltaX: 0, deltaY: 12, deltaMode: 0, bubbles: true, cancelable: true }));
    surface.dispatchEvent(new WheelEvent("wheel", { clientX: 100, clientY: 100, deltaX: 0, deltaY: -18, deltaMode: 0, bubbles: true, cancelable: true }));
    surface.dispatchEvent(new WheelEvent("wheel", { clientX: 100, clientY: 100, deltaX: 0, deltaY: -18, deltaMode: 0, bubbles: true, cancelable: true }));
    gateMouse = false;
    releaseAll(releaseScrolls);
    await settle();

    expect(scrollPayloads().slice(beforeReversal).map(m => [m.deltaY, m.wheelEvents])).toEqual([[10, 1], [24, 2], [-36, 2]]);

    const beforeBottom = scrollPayloads().length;

    gateMouse = true;
    surface.dispatchEvent(new WheelEvent("wheel", { clientX: 100, clientY: 100, deltaX: 0, deltaY: -8, deltaMode: 0, bubbles: true, cancelable: true }));
    surface.dispatchEvent(new WheelEvent("wheel", { clientX: 100, clientY: 100, deltaX: 0, deltaY: -80, deltaMode: 0, bubbles: true, cancelable: true }));
    emulator.scrollToBottom();
    gateMouse = false;
    releaseAll(releaseScrolls);
    await settle();

    expect(scrollPayloads().slice(beforeBottom).map(m => m.deltaY)).toEqual([-8]);

    const beforeParkCalls = ipc.calls.length;

    gateWrite = true;
    emulator.write(new Uint8Array([65]));
    emulator.write(new Uint8Array([66]));
    surface.dispatchEvent(new WheelEvent("wheel", { clientX: 100, clientY: 100, deltaX: 0, deltaY: -40, deltaMode: 0, bubbles: true, cancelable: true }));
    await emit("gpu-terminal:frame", { terminalId: "t-scroll-burst" });
    emulator.park?.();

    const other = createNativeGpuEmulators()("t-scroll-other");

    await other.ready;
    other.show(host, false);
    await afterPaint();
    gateWrite = false;
    releaseAll(releaseWrites);
    await settle();

    const parkedCalls = ipc.calls
      .slice(beforeParkCalls)
      .filter(call => {
        // SAFETY: recorded gpu-terminal IPC payloads carry either `terminalId` or `mouse.terminalId`.
        const args = call.args as { terminalId?: string; mouse?: GpuMousePayload } | undefined;

        return (args?.terminalId ?? args?.mouse?.terminalId) === "t-scroll-burst";
      });

    const hideIndex = parkedCalls.findIndex(
      // SAFETY: `gpu_terminal_set_rect` arguments carry a boolean `visible` field.
      call => call.cmd === "plugin:gpu-terminal|gpu_terminal_set_rect" && (call.args as { visible?: boolean } | undefined)?.visible === false,
    );

    const secondWriteIndex = parkedCalls.findIndex(
      (call, index) => index > 0 && call.cmd === "plugin:gpu-terminal|gpu_terminal_write",
    );

    expect(hideIndex).toBeGreaterThan(-1);
    expect(secondWriteIndex).toBeGreaterThan(hideIndex);

    other.dispose();
    emulator.dispose();
    host.remove();
  });
});
