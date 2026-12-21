import { clearMocks, mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import type { InvokeArgs } from "@tauri-apps/api/core";
import { emit } from "@tauri-apps/api/event";
import { cleanup, fireEvent, render, waitFor } from "@solidjs/testing-library";
import userEvent from "@testing-library/user-event";
import { flush } from "solid-js";
import { afterEach, describe, expect, it, vi } from "vitest";
import { strayKey } from "../keys/stray";
import { ConnectedProjectContext } from "../state/connectedProject";
import { rpcCalls } from "../testing/appFixture";
import { info, terminal } from "../testing/nodes";
import { ToastHost } from "../testing/toastHost";
import { registerBubbleCutoutStack } from "./nativeBubbleCutout";
import { createNativeGpuEmulators } from "./nativeEmulator";
import { Pane } from "./Pane";
import { connectFakeProject } from "./paneHarness";

type RecordedCall = { cmd: string; args: InvokeArgs | undefined };

type MockIpcResponse = void | null | boolean | { cols: number; rows: number } | Promise<void>;

const setupMockIpc = (override?: (cmd: string, args: InvokeArgs | undefined) => MockIpcResponse | undefined) => {
  const calls: RecordedCall[] = [];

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

    return null;
  }, { shouldMockEvents: true });

  return {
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

const settle = async () => {
  await Promise.resolve();
  await new Promise(resolve => setTimeout(resolve, 20));
};

const renderGpuPane = async () => {
  vi.stubGlobal("matchMedia", () => ({
    matches: false,
    addListener() {},
    removeListener() {},
    addEventListener() {},
    removeEventListener() {},
  }));

  const { app, connected } = await connectFakeProject([terminal("a")], [info("t-a")]);
  const factory = createNativeGpuEmulators();

  const rendered = render(() => (
    <ToastHost>
      <ConnectedProjectContext value={connected}>
        <Pane createEmulator={factory} />
      </ConnectedProjectContext>
    </ToastHost>
  ));

  const host = rendered.container.querySelector<HTMLElement>(".pane-screen");

  if (!host) throw new Error("expected .pane-screen");

  mockRect(host, { x: 0, y: 0, width: 800, height: 600 });
  connected.rail.select("a");
  flush();

  const sentinel = await waitFor(() => {
    const found = rendered.container.querySelector<HTMLElement>(".gpu-terminal-sentinel");

    if (!found) throw new Error("expected .gpu-terminal-sentinel");

    return found;
  });

  return { app, container: rendered.container, host, sentinel };
};

const disposers: (() => void)[] = [];

const track = <T extends { dispose: () => void }>(emulator: T): T => {
  disposers.push(() => emulator.dispose());

  return emulator;
};

afterEach(() => {
  for (const dispose of disposers.splice(0)) dispose();

  registerBubbleCutoutStack(null);
  cleanup();
  clearMocks();
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

describe("GPUI terminal focus handoff to DOM inputs", () => {
  it("gt4_cmd_f_opens_find_without_synthetic_blur", async () => {
    let releaseFocusFalse: (() => void) | undefined;

    const ipc = setupMockIpc((cmd, args) => {
      // SAFETY: gpu_terminal_focus always receives `{ terminalId, focused }`.
      if (cmd === "plugin:gpu-terminal|gpu_terminal_focus" && (args as { focused: boolean }).focused === false) {
        return new Promise<void>(resolve => { releaseFocusFalse = resolve; });
      }

      return undefined;
    });

    const { container } = await renderGpuPane();

    await waitFor(() => expect(ipc.forCmd("gpu_terminal_focus").at(-1)?.args).toEqual({ terminalId: "t-a", focused: true }));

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

    const findInput = await waitFor(() => {
      const found = container.querySelector<HTMLInputElement>('input[aria-label="Find in Terminal"]');

      if (!found) throw new Error("expected Find input");

      return found;
    });

    const blurs = vi.fn();

    // listener-owner: test-local input unmounted by cleanup().
    findInput.addEventListener("blur", blurs);
    await waitFor(() => expect(releaseFocusFalse).toBeDefined());
    releaseFocusFalse?.();
    await settle();

    expect(document.activeElement).toBe(findInput);
    expect(blurs).not.toHaveBeenCalled();
    expect(ipc.forCmd("gpu_terminal_focus").at(-1)?.args).toEqual({ terminalId: "t-a", focused: false });
  });

  it("z3788a_cmd_f_refocuses_open_find", async () => {
    const ipc = setupMockIpc();
    const { container, sentinel } = await renderGpuPane();

    await waitFor(() => expect(ipc.forCmd("gpu_terminal_focus").at(-1)?.args).toEqual({ terminalId: "t-a", focused: true }));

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

    const findInput = await waitFor(() => {
      const found = container.querySelector<HTMLInputElement>('input[aria-label="Find in Terminal"]');

      if (!found) throw new Error("expected Find input");

      return found;
    });

    fireEvent.input(findInput, { target: { value: "needle" } });
    flush();

    sentinel.focus();
    await waitFor(() => expect(ipc.forCmd("gpu_terminal_focus").at(-1)?.args).toEqual({ terminalId: "t-a", focused: true }));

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

    await waitFor(() => expect(document.activeElement).toBe(findInput));
    expect(findInput.selectionStart).toBe(0);
    expect(findInput.selectionEnd).toBe("needle".length);
    await waitFor(() => expect(ipc.forCmd("gpu_terminal_focus").at(-1)?.args).toEqual({ terminalId: "t-a", focused: false }));
  });

  it("gt4_webview_wake_sentinel_focus_does_not_bounce_native_focus", async () => {
    const ipc = setupMockIpc();
    const host = document.createElement("div");

    mockRect(host, { x: 0, y: 0, width: 800, height: 600 });
    document.body.append(host);

    const emulator = createNativeGpuEmulators()("t-wake");

    await emulator.ready;
    emulator.show(host, true);
    await waitFor(() => expect(ipc.forCmd("gpu_terminal_focus").at(-1)?.args).toEqual({ terminalId: "t-wake", focused: true }));

    const sentinel = host.querySelector<HTMLElement>(".gpu-terminal-sentinel");

    if (!sentinel) throw new Error("expected .gpu-terminal-sentinel");

    const focusCountBefore = ipc.forCmd("gpu_terminal_focus").length;

    sentinel.dispatchEvent(new FocusEvent("blur", { relatedTarget: null, bubbles: false }));
    sentinel.dispatchEvent(new FocusEvent("focus", { relatedTarget: null, bubbles: false }));
    await settle();

    expect(ipc.forCmd("gpu_terminal_focus")).toHaveLength(focusCountBefore);

    const externalInput = document.createElement("input");

    document.body.append(externalInput);
    externalInput.focus();
    await waitFor(() => expect(ipc.forCmd("gpu_terminal_focus").at(-1)?.args).toEqual({ terminalId: "t-wake", focused: false }));
    expect(ipc.forCmd("gpu_terminal_focus").slice(focusCountBefore).map(call => call.args)).toEqual([
      { terminalId: "t-wake", focused: false },
    ]);

    emulator.dispose();
    externalInput.remove();
    host.remove();
  });

  it("gt4_blur_to_commit_rename_input_keeps_session", async () => {
    let releaseFocusFalse: (() => void) | undefined;

    const ipc = setupMockIpc((cmd, args) => {
      // SAFETY: gpu_terminal_focus always receives `{ terminalId, focused }`.
      if (cmd === "plugin:gpu-terminal|gpu_terminal_focus" && (args as { focused: boolean }).focused === false) {
        return new Promise<void>(resolve => { releaseFocusFalse = resolve; });
      }

      return undefined;
    });

    const host = document.createElement("div");

    mockRect(host, { x: 0, y: 0, width: 800, height: 600 });
    document.body.append(host);

    const emulator = createNativeGpuEmulators()("t-rename");

    await emulator.ready;
    emulator.show(host, true);
    await waitFor(() => expect(ipc.forCmd("gpu_terminal_focus").at(-1)?.args).toEqual({ terminalId: "t-rename", focused: true }));

    const renameInput = document.createElement("input");

    renameInput.value = "Old Title";
    const committedOnBlur = vi.fn();

    // listener-owner: test-local input removed at end of test.
    renameInput.addEventListener("blur", committedOnBlur);
    document.body.append(renameInput);

    renameInput.focus();
    renameInput.select();
    await waitFor(() => expect(releaseFocusFalse).toBeDefined());
    releaseFocusFalse?.();
    await settle();

    expect(document.activeElement).toBe(renameInput);
    expect(renameInput.selectionStart).toBe(0);
    expect(renameInput.selectionEnd).toBe("Old Title".length);
    expect(committedOnBlur).not.toHaveBeenCalled();

    emulator.dispose();
    renameInput.remove();
    host.remove();
  });

  it("gt4_focus_release_bypasses_blocked_write_queue", async () => {
    let releaseWrite: (() => void) | undefined;

    const ipc = setupMockIpc((cmd) => {
      if (cmd === "plugin:gpu-terminal|gpu_terminal_write") {
        return new Promise<void>(resolve => { releaseWrite = resolve; });
      }

      return undefined;
    });

    const host = document.createElement("div");

    mockRect(host, { x: 0, y: 0, width: 800, height: 600 });
    document.body.append(host);

    const emulator = createNativeGpuEmulators()("t-hol");

    await emulator.ready;
    emulator.show(host, true);
    await waitFor(() => expect(ipc.forCmd("gpu_terminal_focus").at(-1)?.args).toEqual({ terminalId: "t-hol", focused: true }));

    emulator.write(new TextEncoder().encode("streaming output"));
    await waitFor(() => expect(releaseWrite).toBeDefined());

    const input = document.createElement("input");

    document.body.append(input);
    input.focus();

    await waitFor(() => expect(ipc.forCmd("gpu_terminal_focus").at(-1)?.args).toEqual({ terminalId: "t-hol", focused: false }));
    releaseWrite?.();
    await settle();

    emulator.dispose();
    input.remove();
    host.remove();
  });

  it("gt4_rapid_dom_focus_supersedes_in_flight_native_focus", async () => {
    let releaseAttach: (() => void) | undefined;

    const ipc = setupMockIpc((cmd) => {
      if (cmd === "plugin:gpu-terminal|gpu_terminal_attach") {
        return new Promise<void>(resolve => { releaseAttach = resolve; });
      }

      return undefined;
    });

    const host = document.createElement("div");

    mockRect(host, { x: 0, y: 0, width: 800, height: 600 });
    document.body.append(host);

    const emulator = createNativeGpuEmulators()("t-rapid");

    await emulator.ready;
    emulator.show(host, true);
    await waitFor(() => expect(releaseAttach).toBeDefined());

    const input = document.createElement("input");

    document.body.append(input);
    input.focus();

    releaseAttach?.();
    await settle();

    expect(document.activeElement).toBe(input);
    expect(ipc.forCmd("gpu_terminal_focus").map(call => call.args)).toEqual([
      { terminalId: "t-rapid", focused: false },
    ]);

    emulator.dispose();
    input.remove();
    host.remove();
  });

  it("gt4_focusin_releases_pending_visible_focus_after_native_blur", async () => {
    const ipc = setupMockIpc();
    const bubble = document.createElement("section");

    bubble.className = "bubble";
    bubble.hidden = true;
    const body = document.createElement("div");

    body.className = "bubble-body";
    bubble.append(body);
    document.body.append(bubble);
    mockRect(body, { x: 40, y: 80, width: 640, height: 420 });

    const emulator = createNativeGpuEmulators()("t-pending");

    await emulator.ready;
    emulator.show(body, false);
    await settle();

    emulator.focus();
    await emit("gpu-terminal:focus", { terminalId: "t-pending", focused: false });
    await settle();

    const input = document.createElement("input");

    document.body.append(input);
    input.focus();
    await settle();

    bubble.hidden = false;
    emulator.redraw?.();
    await settle();

    expect(document.activeElement).toBe(input);
    expect(ipc.forCmd("gpu_terminal_focus").at(-1)?.args).toEqual({ terminalId: "t-pending", focused: false });

    emulator.dispose();
    input.remove();
    bubble.remove();
  });

  it("gt4_stale_native_focus_event_does_not_steal_external_input", async () => {
    const ipc = setupMockIpc();
    const host = document.createElement("div");

    mockRect(host, { x: 0, y: 0, width: 800, height: 600 });
    document.body.append(host);

    const emulator = track(createNativeGpuEmulators()("t-stale-evt"));

    await emulator.ready;
    emulator.show(host, true);
    await waitFor(() => expect(ipc.forCmd("gpu_terminal_focus").at(-1)?.args).toEqual({ terminalId: "t-stale-evt", focused: true }));

    const input = document.createElement("input");

    document.body.append(input);
    input.focus();
    await waitFor(() => expect(ipc.forCmd("gpu_terminal_focus").at(-1)?.args).toEqual({ terminalId: "t-stale-evt", focused: false }));
    await settle();

    const countBefore = ipc.forCmd("gpu_terminal_focus").length;

    await emit("gpu-terminal:focus", { terminalId: "t-stale-evt", focused: true });
    await waitFor(() => expect(ipc.forCmd("gpu_terminal_focus").length).toBeGreaterThan(countBefore));

    expect(document.activeElement).toBe(input);
    expect(ipc.forCmd("gpu_terminal_focus").at(-1)?.args).toEqual({ terminalId: "t-stale-evt", focused: false });

    input.remove();
    host.remove();
  });

  it("gt4_bubble_focus_releases_to_dom_input", async () => {
    const ipc = setupMockIpc();
    const stack = document.createElement("div");

    stack.className = "centre-stack";
    const area = document.createElement("div");

    area.className = "project-center-area";
    area.getBoundingClientRect = () => new DOMRect(300, 32, 1000, 800);
    stack.append(area);
    document.body.append(stack);
    registerBubbleCutoutStack(stack, area);

    const bubble = document.createElement("div");

    bubble.className = "bubble";
    const body = document.createElement("div");

    body.className = "bubble-body";
    body.getBoundingClientRect = () => new DOMRect(400, 132, 600, 500);
    bubble.append(body);
    document.body.append(bubble);

    const emulator = createNativeGpuEmulators()("t-bubble-input");

    await emulator.ready;
    emulator.show(body, true);
    await waitFor(() => expect(stack.dataset.gpuBubbleFocused).toBe("true"));

    const input = document.createElement("input");

    document.body.append(input);
    input.focus();

    await waitFor(() => expect(ipc.forCmd("gpu_terminal_focus").at(-1)?.args).toEqual({ terminalId: "t-bubble-input", focused: false }));
    expect(stack.dataset.gpuBubbleFocused).toBeUndefined();
    expect(document.activeElement).toBe(input);

    emulator.dispose();
    input.remove();
    bubble.remove();
    stack.remove();
  });

  it("z3788a_escape_in_find_returns_native_focus", async () => {
    const ipc = setupMockIpc();
    const { container, sentinel } = await renderGpuPane();

    await waitFor(() => expect(ipc.forCmd("gpu_terminal_focus").at(-1)?.args).toEqual({ terminalId: "t-a", focused: true }));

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

    const findInput = await waitFor(() => {
      const found = container.querySelector<HTMLInputElement>('input[aria-label="Find in Terminal"]');

      if (!found) throw new Error("expected Find input");

      return found;
    });

    await waitFor(() => expect(ipc.forCmd("gpu_terminal_focus").at(-1)?.args).toEqual({ terminalId: "t-a", focused: false }));

    findInput.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", code: "Escape", bubbles: true, cancelable: true }));
    flush();

    await waitFor(() => expect(container.querySelector('input[aria-label="Find in Terminal"]')).toBeNull());
    expect(document.activeElement).toBe(sentinel);
    await waitFor(() => expect(ipc.forCmd("gpu_terminal_focus").at(-1)?.args).toEqual({ terminalId: "t-a", focused: true }));
  });

  it("gt4_keyboard_tab_into_sentinel_claims_native_focus", async () => {
    const ipc = setupMockIpc();
    const host = document.createElement("div");

    mockRect(host, { x: 0, y: 0, width: 800, height: 600 });
    document.body.append(host);

    const emulator = track(createNativeGpuEmulators()("t-tab"));

    await emulator.ready;
    emulator.show(host, false);
    await settle();

    const sentinel = host.querySelector<HTMLElement>(".gpu-terminal-sentinel");

    if (!sentinel) throw new Error("expected .gpu-terminal-sentinel");

    const button = document.createElement("button");

    document.body.append(button);
    button.focus();

    sentinel.focus();
    await waitFor(() => expect(ipc.forCmd("gpu_terminal_focus").at(-1)?.args).toEqual({ terminalId: "t-tab", focused: true }));

    button.focus();
    await waitFor(() => expect(ipc.forCmd("gpu_terminal_focus").at(-1)?.args).toEqual({ terminalId: "t-tab", focused: false }));
    await settle();

    const countBefore = ipc.forCmd("gpu_terminal_focus").length;

    sentinel.dispatchEvent(new FocusEvent("focus", { relatedTarget: null, bubbles: false }));
    await waitFor(() => expect(ipc.forCmd("gpu_terminal_focus")).toHaveLength(countBefore + 1));
    expect(ipc.forCmd("gpu_terminal_focus").at(-1)?.args).toEqual({ terminalId: "t-tab", focused: true });

    button.remove();
    host.remove();
  });

  it("u7158b_a_stray_character_reaches_the_gpu_terminal_once", async () => {
    setupMockIpc();
    const { app, sentinel } = await renderGpuPane();
    const button = document.createElement("button");
    const stray = (event: KeyboardEvent) => strayKey(event, false);

    document.body.append(button);
    button.focus();
    // listener-owner: removed again before the assertions.
    document.addEventListener("keydown", stray, true);
    await userEvent.keyboard("x");
    document.removeEventListener("keydown", stray, true);

    expect(document.activeElement).toBe(sentinel);
    await waitFor(() => expect(rpcCalls(app, "terminal.write")).toEqual([{ id: "t-a", data: btoa("x") }]));

    button.remove();
  });

  it("u7158b_after_stray_printable_key_non_printable_keys_reach_the_gpu_terminal", async () => {
    setupMockIpc();
    const { app, sentinel } = await renderGpuPane();
    const button = document.createElement("button");
    const stray = (event: KeyboardEvent) => strayKey(event, false);

    document.body.append(button);
    button.focus();
    // listener-owner: removed again before the assertions.
    document.addEventListener("keydown", stray, true);
    await userEvent.keyboard("x{Backspace}{ArrowLeft}{ArrowRight}{ArrowUp}{ArrowDown}{Enter}{Tab}{Escape}{Delete}{Control>}c{/Control}");
    document.removeEventListener("keydown", stray, true);

    expect(document.activeElement).toBe(sentinel);
    await waitFor(() => expect(rpcCalls(app, "terminal.write")).toEqual([
      "x",
      "\x7f",
      "\x1b[D",
      "\x1b[C",
      "\x1b[A",
      "\x1b[B",
      "\r",
      "\t",
      "\x1b",
      "\x1b[3~",
      "\x03",
    ].map(text => ({ id: "t-a", data: btoa(text) }))));

    button.remove();
  });

  it("u7158c_non_printable_first_key_keeps_focus_outside_gpu_terminal", async () => {
    setupMockIpc();
    const { app } = await renderGpuPane();
    const button = document.createElement("button");
    const stray = (event: KeyboardEvent) => strayKey(event, false);

    document.body.append(button);
    button.focus();
    // listener-owner: removed again before the assertions.
    document.addEventListener("keydown", stray, true);
    await userEvent.keyboard("{Backspace}{ArrowLeft}");
    document.removeEventListener("keydown", stray, true);
    await settle();

    expect(document.activeElement).toBe(button);
    expect(rpcCalls(app, "terminal.write")).toEqual([]);

    button.remove();
  });
});
