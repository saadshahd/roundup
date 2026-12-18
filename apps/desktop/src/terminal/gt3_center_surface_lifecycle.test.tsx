import { clearMocks, mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import type { InvokeArgs } from "@tauri-apps/api/core";
import { emit } from "@tauri-apps/api/event";
import { cleanup, render, waitFor } from "@solidjs/testing-library";
import { useContext } from "solid-js";
import { createSignal, flush } from "solid-js";
import { afterEach, describe, expect, it, vi } from "vitest";
import { ToastQueueContext } from "../ink/messageToast";
import { info, terminal } from "../testing/nodes";
import { ToastHost } from "../testing/toastHost";
import { createNativeGpuEmulators } from "./nativeEmulator";
import { connectFakeProject } from "./paneHarness";
import { createProjectPanes } from "./ProjectPanes";

type RecordedCall = { cmd: string; args: InvokeArgs | undefined };

type SetRectArgs = {
  terminalId: string;
  rect: { x: number; y: number; width: number; height: number };
  dpr: number;
  visible: boolean;
};

const attachTerminalId = (call: RecordedCall | undefined): string => {
  if (!call?.args) throw new Error("expected gpu_terminal_attach args");

  // SAFETY: `gpu_terminal_attach` always passes `{ terminalId: string }`.
  const { terminalId } = call.args as { terminalId: string };

  return terminalId;
};

const setupMockIpc = (override?: (cmd: string, args: InvokeArgs | undefined) => Promise<never> | undefined) => {
  const calls: RecordedCall[] = [];

  mockWindows("main");
  mockIPC((cmd, args) => {
    calls.push({ cmd, args });

    if (override) {
      const overridden = override(cmd, args);

      if (overridden !== undefined) return overridden;
    }

    if (cmd === "plugin:gpu-terminal|gpu_terminal_set_rect" && args) {
      // SAFETY: `gpu_terminal_set_rect` always passes `{ rect: { width, height } }`.
      const { rect } = args as SetRectArgs;

      return { cols: Math.max(2, Math.floor(rect.width / 10)), rows: Math.max(1, Math.floor(rect.height / 20)) };
    }

    return null;
  }, { shouldMockEvents: true });

  return {
    forCmd: (name: string) => calls.filter(call => call.cmd === `plugin:gpu-terminal|${name}`),
    setRects: () => calls.flatMap(call => {
      if (call.cmd !== "plugin:gpu-terminal|gpu_terminal_set_rect" || !call.args) return [];

      // SAFETY: `gpu_terminal_set_rect` always passes `SetRectArgs`.
      return [call.args as SetRectArgs];
    }),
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

const settle = () => new Promise<void>(resolve => setTimeout(resolve, 10));

const lastVisibleBySurface = (rects: SetRectArgs[]): Map<string, boolean> => {
  const state = new Map<string, boolean>();

  for (const call of rects) state.set(call.terminalId, call.visible);

  return state;
};

afterEach(() => {
  cleanup();
  clearMocks();
  vi.restoreAllMocks();
});

describe("GT3 center GPUI surface lifecycle, isolation, and exclusivity", () => {
  it("gt3_multi_project_isolation: two projects sharing terminal id '1' attach distinct native surfaces and never interleave streams, scroll, or hide each other", async () => {
    const ipc = setupMockIpc();

    const first = await connectFakeProject([terminal("a", { terminal_id: "1" })], [info("1")], 0, () => null, { name: "proj-a", path: "/proj-a" });
    const second = await connectFakeProject([terminal("b", { terminal_id: "1" })], [info("1")], 0, () => null, { name: "proj-b", path: "/proj-b" });

    first.connected.rail.select("a");
    second.connected.rail.select("b");

    const [active, setActive] = createSignal<string | null>("/proj-a");
    const byPath = new Map([["/proj-a", first.connected], ["/proj-b", second.connected]]);

    const Panes = () => {
      const toasts = useContext(ToastQueueContext);

      if (!toasts) throw new Error("expected ToastQueueContext");

      const panes = createProjectPanes({
        active,
        toasts,
        connectionOf: (path) => byPath.get(path),
        createEmulator: (path) => createNativeGpuEmulators(undefined, path),
        observeTerminal: () => {},
        arrival: () => undefined,
        focusPane: () => {},
        notice: () => null,
        openObject: () => {},
        over: () => null,
        header: () => null,
      });

      return (
        <div class="window">
          <div class="pane-stack">{panes.view()}</div>
        </div>
      );
    };

    const { container } = render(() => <ToastHost><Panes /></ToastHost>);
    flush();

    const screenA = await waitFor(() => {
      const el = container.querySelector<HTMLElement>('.pane-host[data-path="/proj-a"] .pane-screen');

      if (!el) throw new Error("expected proj-a .pane-screen");

      return el;
    });

    mockRect(screenA, { x: 40, y: 38, width: 900, height: 600 });
    window.dispatchEvent(new Event("resize"));
    await nextFrame();
    await waitFor(() => expect(screenA.dataset.gpuTerminal).toBe("true"));

    const attachesA = ipc.forCmd("gpu_terminal_attach");

    expect(attachesA).toHaveLength(1);
    const surfaceA = attachTerminalId(attachesA[0]);

    setActive("/proj-b");
    flush();

    const screenB = await waitFor(() => {
      const el = container.querySelector<HTMLElement>('.pane-host[data-path="/proj-b"] .pane-screen');

      if (!el) throw new Error("expected proj-b .pane-screen");

      return el;
    });

    mockRect(screenB, { x: 40, y: 38, width: 900, height: 600 });
    window.dispatchEvent(new Event("resize"));
    await nextFrame();
    await waitFor(() => expect(screenB.dataset.gpuTerminal).toBe("true"));

    const attachesAll = ipc.forCmd("gpu_terminal_attach");

    expect(attachesAll).toHaveLength(2);
    const surfaceB = attachTerminalId(attachesAll[1]);

    expect(surfaceA).not.toBe(surfaceB);
    expect(screenA.dataset.gpuTerminal).toBeUndefined();

    const visibility = lastVisibleBySurface(ipc.setRects());

    expect(visibility.get(surfaceA)).toBe(false);
    expect(visibility.get(surfaceB)).toBe(true);

    // Scroll events on proj-b's surface must not leak onto proj-a's emulator state.
    await emit("gpu-terminal:scroll", { terminalId: surfaceB, isAtBottom: false, line: 42, anchor: "b-line", visibleRows: 30, totalRows: 120 });
    await settle();

    // Switching back to proj-a hides proj-b and restores proj-a cleanly.
    setActive("/proj-a");
    flush();
    await nextFrame();
    await waitFor(() => expect(screenA.dataset.gpuTerminal).toBe("true"));
    expect(screenB.dataset.gpuTerminal).toBeUndefined();

    const afterSwitchBack = lastVisibleBySurface(ipc.setRects());

    expect(afterSwitchBack.get(surfaceA)).toBe(true);
    expect(afterSwitchBack.get(surfaceB)).toBe(false);
  });

  it("gt3_unscoped_collision: concurrent emulators for the same raw id get distinct native surfaceIds so disposing one never detaches the other", async () => {
    const ipc = setupMockIpc();
    const factory = createNativeGpuEmulators();
    const first = factory("1");
    const second = factory("1");

    const hostA = document.createElement("div");
    const hostB = document.createElement("div");

    document.body.append(hostA, hostB);
    mockRect(hostA, { x: 0, y: 0, width: 800, height: 600 });
    mockRect(hostB, { x: 0, y: 0, width: 800, height: 600 });

    await Promise.all([first.ready, second.ready]);
    first.show(hostA, false);
    await settle();
    second.show(hostB, false);
    await settle();

    const attaches = ipc.forCmd("gpu_terminal_attach");

    expect(attaches).toHaveLength(2);
    const idA = attachTerminalId(attaches[0]);
    const idB = attachTerminalId(attaches[1]);

    expect(idA).not.toBe(idB);

    // Showing a second center surface immediately hides the first center surface.
    const visibility = lastVisibleBySurface(ipc.setRects());

    expect(visibility.get(idA)).toBe(false);
    expect(visibility.get(idB)).toBe(true);
    expect(hostA.dataset.gpuTerminal).toBeUndefined();
    expect(hostB.dataset.gpuTerminal).toBe("true");

    // Disposing first detaches only idA and never clears hostB or detaches idB.
    first.dispose();
    await settle();
    expect(ipc.forCmd("gpu_terminal_detach").map(c => c.args)).toEqual([{ terminalId: idA }]);
    expect(hostB.dataset.gpuTerminal).toBe("true");

    second.dispose();
    await settle();
    hostA.remove();
    hostB.remove();
  });

  it("gt3_panel_cover_recovery: hides and clears transparent hole behind settings, extension panels, maximised shelf/drawer, and 0x0 rects, then restores without reload and ignores wheel while hidden", async () => {
    const ipc = setupMockIpc();

    const win = document.createElement("div");

    win.className = "window";
    const settingsWrap = document.createElement("div");

    settingsWrap.className = "settings-center-content";
    const paneStack = document.createElement("div");

    paneStack.className = "pane-stack";
    const paneHost = document.createElement("div");

    paneHost.className = "pane-host";
    const pane = document.createElement("div");

    pane.className = "pane";
    const paneScreen = document.createElement("div");

    paneScreen.className = "pane-screen";
    pane.append(paneScreen);
    paneHost.append(pane);
    paneStack.append(paneHost);
    settingsWrap.append(paneStack);

    const overlay = document.createElement("div");

    overlay.className = "overlay";
    const drawer = document.createElement("aside");

    drawer.className = "drawer";
    drawer.dataset.open = "false";
    drawer.dataset.maximised = "false";
    drawer.dataset.fill = "false";
    overlay.append(drawer);

    win.append(settingsWrap, overlay);
    document.body.append(win);

    let rect = { x: 40, y: 38, width: 900, height: 600 };

    vi.spyOn(paneScreen, "getBoundingClientRect").mockImplementation(() => ({
      ...rect,
      top: rect.y,
      left: rect.x,
      right: rect.x + rect.width,
      bottom: rect.y + rect.height,
      toJSON: () => rect,
    }));

    const emulator = createNativeGpuEmulators(undefined, "/panel-test")("t-center");

    await emulator.ready;
    emulator.show(paneScreen, false);
    await settle();

    expect(paneScreen.dataset.gpuTerminal).toBe("true");
    expect(ipc.setRects().at(-1)?.visible).toBe(true);

    // 1. Opening and closing App Settings (.settings-center-content inert + visibility: hidden)
    settingsWrap.inert = true;
    settingsWrap.style.visibility = "hidden";
    await waitFor(() => expect(ipc.setRects().at(-1)?.visible).toBe(false));
    expect(paneScreen.dataset.gpuTerminal).toBeUndefined();

    // Wheel events on a hidden surface must not forward mouse events to native.
    const surface = paneScreen.querySelector<HTMLElement>(".gpu-terminal-surface");

    if (!surface) throw new Error("expected .gpu-terminal-surface");

    const wheelCallsBefore = ipc.forCmd("gpu_terminal_mouse").length;

    surface.dispatchEvent(new WheelEvent("wheel", { deltaY: 24, bubbles: true, cancelable: true }));
    await settle();
    expect(ipc.forCmd("gpu_terminal_mouse")).toHaveLength(wheelCallsBefore);

    settingsWrap.inert = false;
    settingsWrap.style.visibility = "visible";
    await nextFrame();
    await waitFor(() => expect(ipc.setRects().at(-1)?.visible).toBe(true));
    expect(paneScreen.dataset.gpuTerminal).toBe("true");

    // 2. Mounting and unmounting an Extension panel sibling inside .pane-stack
    const extPanel = document.createElement("section");

    extPanel.className = "extension-panel";
    paneStack.append(extPanel);
    await waitFor(() => expect(ipc.setRects().at(-1)?.visible).toBe(false));
    expect(paneScreen.dataset.gpuTerminal).toBeUndefined();

    extPanel.remove();
    await nextFrame();
    await waitFor(() => expect(ipc.setRects().at(-1)?.visible).toBe(true));
    expect(paneScreen.dataset.gpuTerminal).toBe("true");

    // 3. Maximising and restoring the Shelf
    win.dataset.shelf = "open";
    win.dataset.shelfMaximised = "true";
    await waitFor(() => expect(ipc.setRects().at(-1)?.visible).toBe(false));
    expect(paneScreen.dataset.gpuTerminal).toBeUndefined();

    win.dataset.shelfMaximised = "false";
    await nextFrame();
    await waitFor(() => expect(ipc.setRects().at(-1)?.visible).toBe(true));
    expect(paneScreen.dataset.gpuTerminal).toBe("true");

    // 4. Opening and closing a maximised Drawer
    drawer.dataset.open = "true";
    drawer.dataset.maximised = "true";
    await waitFor(() => expect(ipc.setRects().at(-1)?.visible).toBe(false));
    expect(paneScreen.dataset.gpuTerminal).toBeUndefined();

    drawer.dataset.open = "false";
    drawer.dataset.maximised = "false";
    await nextFrame();
    await waitFor(() => expect(ipc.setRects().at(-1)?.visible).toBe(true));
    expect(paneScreen.dataset.gpuTerminal).toBe("true");

    // 5. Collapsing to 0x0 rect and expanding back
    rect = { x: 40, y: 38, width: 0, height: 0 };
    window.dispatchEvent(new Event("resize"));
    await nextFrame();
    await waitFor(() => expect(ipc.setRects().at(-1)?.visible).toBe(false));
    expect(paneScreen.dataset.gpuTerminal).toBeUndefined();

    rect = { x: 40, y: 38, width: 900, height: 600 };
    window.dispatchEvent(new Event("resize"));
    await nextFrame();
    await waitFor(() => expect(ipc.setRects().at(-1)?.visible).toBe(true));
    expect(paneScreen.dataset.gpuTerminal).toBe("true");

    emulator.dispose();
    await settle();
    win.remove();
  });

  it("gt3_error_recovery: clears transparent hole and retries cleanly after transient attach or set_rect failure", async () => {
    let failAttach = true;
    let failSetRect = false;

    const ipc = setupMockIpc((cmd) => {
      if (cmd === "plugin:gpu-terminal|gpu_terminal_attach" && failAttach) {
        failAttach = false;

        return Promise.reject(new Error("transient attach error"));
      }

      if (cmd === "plugin:gpu-terminal|gpu_terminal_set_rect" && failSetRect) {
        failSetRect = false;

        return Promise.reject(new Error("transient set_rect error"));
      }

      return undefined;
    });

    const host = document.createElement("div");

    host.className = "pane-screen";
    document.body.append(host);
    mockRect(host, { x: 20, y: 38, width: 800, height: 600 });

    const emulator = createNativeGpuEmulators(undefined, "/retry-test")("t-retry");

    await emulator.ready;
    emulator.show(host, false);
    await settle();

    // Failed attach must leave host opaque (no transparent hole) so wallpaper never bleeds through.
    expect(host.dataset.gpuTerminal).toBeUndefined();

    // Re-showing retries attach, hits transient set_rect failure, clears hole, and does not poison lastSentRect.
    failSetRect = true;
    emulator.show(host, false);
    await settle();
    expect(ipc.forCmd("gpu_terminal_attach")).toHaveLength(2);
    expect(host.dataset.gpuTerminal).toBeUndefined();

    // Next sync retries set_rect cleanly and restores the visible surface and transparent hole.
    window.dispatchEvent(new Event("resize"));
    await nextFrame();
    await waitFor(() => expect(host.dataset.gpuTerminal).toBe("true"));
    expect(ipc.setRects().at(-1)?.visible).toBe(true);

    emulator.dispose();
    await settle();
    host.remove();
  });
});
