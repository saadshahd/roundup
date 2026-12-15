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
import { createNativeGpuEmulators, parseRgba, themeToPalette } from "./nativeEmulator";
import { Pane } from "./Pane";
import { connectFakeProject } from "./paneHarness";
import type { Screens } from "./screens";
import type { TerminalTheme } from "./theme";

type RecordedCall = { cmd: string; args: InvokeArgs | undefined };

const setupMockIpc = () => {
  const calls: RecordedCall[] = [];
  let currentSelection = "selected text";

  mockWindows("main");
  mockIPC((cmd, args) => {
    calls.push({ cmd, args });

    if (cmd === "plugin:gpu-terminal|gpu_terminal_find") return true;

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

afterEach(() => {
  setResizeDragging(false);
  cleanup();
  clearMocks();
  delete window.__ROUNDUP_GPU_TERMINAL__;
  localStorage.clear();
  sessionStorage.clear();
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

describe("gpuTerminal runtime flag", () => {
  it("defaults off and enables via window global or localStorage", () => {
    expect(isGpuTerminalEnabled()).toBe(false);

    window.__ROUNDUP_GPU_TERMINAL__ = true;
    expect(isGpuTerminalEnabled()).toBe(true);
    delete window.__ROUNDUP_GPU_TERMINAL__;

    localStorage.setItem("roundup.gpuTerminal", "1");
    expect(isGpuTerminalEnabled()).toBe(true);
  });

  it("lazyXtermEmulators loads NativeEmulator when flag is enabled", async () => {
    const ipc = setupMockIpc();

    window.__ROUNDUP_GPU_TERMINAL__ = true;
    const host = document.createElement("div");

    document.body.append(host);
    mockRect(host, { x: 10, y: 20, width: 640, height: 480 });

    const emulator = lazyXtermEmulators()("t-flag");

    emulator.show(host, false);
    await emulator.ready;

    await waitFor(() => expect(ipc.forCmd("gpu_terminal_attach")).toHaveLength(1));
    expect(host.dataset.gpuTerminal).toBe("true");
    emulator.dispose();
    host.remove();
  });
});

describe("NativeEmulator contract and events", () => {
  it("parses CSS colors and converts TerminalTheme into ThemePalette", () => {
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

  it("implements write, resize, font, theme, find, selection, serialize, turns, playLines, scroll, park, and dispose", async () => {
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
    expect(host.dataset.gpuTerminal).toBe("true");
    expect(ipc.forCmd("gpu_terminal_attach")).toHaveLength(1);
    expect(ipc.forCmd("gpu_terminal_set_theme")).toHaveLength(1);
    expect(ipc.forCmd("gpu_terminal_set_font")).toHaveLength(1);

    const parsed = vi.fn();

    emulator.write(new Uint8Array([65, 66]), parsed);
    await waitFor(() => expect(parsed).toHaveBeenCalledOnce());
    expect(ipc.forCmd("gpu_terminal_write")[0]?.args).toEqual({ terminalId: "t-1", bytes: [65, 66] });

    emulator.setSize({ cols: 100, rows: 30 });
    expect(ipc.forCmd("gpu_terminal_resize").at(-1)?.args).toEqual({ terminalId: "t-1", cols: 100, rows: 30 });

    emulator.setFontSize(16);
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
    expect(ipc.forCmd("gpu_terminal_set_pictures")[0]?.args).toEqual({
      terminalId: "t-1",
      pictures: { p1: "/tmp/pic.png" },
    });

    emulator.paste("hello paste");
    expect(ipc.forCmd("gpu_terminal_paste")[0]?.args).toEqual({ terminalId: "t-1", text: "hello paste" });

    emulator.restoreScroll?.({ line: 12, anchor: "cmd" });
    expect(ipc.forCmd("gpu_terminal_restore_scroll")[0]?.args).toEqual({
      terminalId: "t-1",
      place: { line: 12, anchor: "cmd" },
    });

    emulator.reset();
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
    expect(emulator.isAtBottom()).toBe(true);
    expect(ipc.forCmd("gpu_terminal_scroll_to_bottom")).toHaveLength(1);

    emulator.park?.();
    expect(host.dataset.gpuTerminal).toBeUndefined();
    expect(ipc.forCmd("gpu_terminal_set_rect").at(-1)?.args).toMatchObject({ terminalId: "t-1", visible: false });

    emulator.dispose();
    expect(ipc.forCmd("gpu_terminal_detach")).toHaveLength(1);
    host.remove();
  });
});

describe("NativeEmulator geometry sync and Pane integration", () => {
  it("coalesces resize bursts, tracks DPR and layoutMoving, and hides behind overlays", async () => {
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
    expect(ipc.forCmd("gpu_terminal_set_rect").at(-1)?.args).toEqual({
      terminalId: "t-a",
      rect: { x: 200, y: 38, width: 800, height: 600 },
      dpr: 2,
      visible: true,
    });

    // Multiple window resizes within one animation frame coalesce into one set_rect IPC call.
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

    // layoutMoving() drives per-frame geometry sync during sidebar/drawer drags.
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

    // ChangesView covering the Pane sets visible: false; closing restores visible: true.
    connected.showView("changes");
    flush();
    await nextFrame();
    await waitFor(() => expect(ipc.forCmd("gpu_terminal_set_rect").at(-1)?.args).toMatchObject({ visible: false }));

    connected.hideView("changes");
    flush();
    await nextFrame();
    await waitFor(() => expect(ipc.forCmd("gpu_terminal_set_rect").at(-1)?.args).toMatchObject({ visible: true }));

    // MapView covering the Pane sets visible: false.
    connected.showView("map");
    flush();
    await nextFrame();
    await waitFor(() => expect(ipc.forCmd("gpu_terminal_set_rect").at(-1)?.args).toMatchObject({ visible: false }));

    connected.hideView("map");
    flush();
    await nextFrame();
    await waitFor(() => expect(ipc.forCmd("gpu_terminal_set_rect").at(-1)?.args).toMatchObject({ visible: true }));

    // Unselecting (EmptyState) clears data-gpu-terminal and parks visibility.
    connected.rail.select(null);
    flush();
    await waitFor(() => expect(host.dataset.gpuTerminal).toBeUndefined());
    expect(ipc.forCmd("gpu_terminal_set_rect").at(-1)?.args).toMatchObject({ visible: false });
    expect(screens).toBeDefined();
  });

  it("supports Pane focus target and registerKeys chords (Cmd+F, Cmd+=, Cmd+0) in transparent-hole mode", async () => {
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

    // Cmd+F opens Find over the transparent-hole surface, Escape restores focus to sentinel.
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

    // Cmd+= grows font size and propagates to gpu_terminal_set_font.
    const beforeFont = ipc.forCmd("gpu_terminal_set_font").length;
    const growEvent = new KeyboardEvent("keydown", { key: "=", code: "Equal", metaKey: true, bubbles: true, cancelable: true });

    sentinel.dispatchEvent(growEvent);
    flush();
    expect(growEvent.defaultPrevented).toBe(true);
    await waitFor(() => expect(ipc.forCmd("gpu_terminal_set_font").length).toBeGreaterThan(beforeFont));
  });
});
