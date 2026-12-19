import { clearMocks, mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import type { InvokeArgs } from "@tauri-apps/api/core";
import { cleanup, render, waitFor } from "@solidjs/testing-library";
import { flush } from "solid-js";
import { afterEach, describe, expect, it, vi } from "vitest";
import { ConnectedProjectContext } from "../state/connectedProject";
import { info, terminal, workstream } from "../testing/nodes";
import { ToastHost } from "../testing/toastHost";
import { toBase64 } from "./base64";
import { createNativeGpuEmulators } from "./nativeEmulator";
import { afterPaint } from "./nativeSurfaceGeometry";
import { Pane } from "./Pane";
import { callsTo, connectFakeProject } from "./paneHarness";

type RecordedCall = { cmd: string; args: InvokeArgs | undefined };

type SetRectArgs = {
  terminalId: string;
  rect: { x: number; y: number; width: number; height: number };
  dpr: number;
  visible: boolean;
};

type ResizeArgs = {
  terminalId: string;
  cols: number;
  rows: number;
};

type WriteArgs = {
  terminalId: string;
  bytes: number[];
};

const mockRect = (element: HTMLElement, rect: { x: number; y: number; width: number; height: number }) =>
  vi.spyOn(element, "getBoundingClientRect").mockReturnValue({
    ...rect,
    top: rect.y,
    left: rect.x,
    right: rect.x + rect.width,
    bottom: rect.y + rect.height,
    toJSON: () => rect,
  });

const countFrames = () => {
  const counter = { frame: 0, stopped: false };
  const tick = () => { if (counter.stopped) return; counter.frame += 1; requestAnimationFrame(tick); };

  requestAnimationFrame(tick);

  return counter;
};

const settle = (ms = 15) => new Promise<void>(resolve => setTimeout(resolve, ms));

const asResize = (call: RecordedCall): ResizeArgs | null => {
  if (call.cmd !== "plugin:gpu-terminal|gpu_terminal_resize" || !call.args) return null;

  // SAFETY: `gpu_terminal_resize` always passes `ResizeArgs`.
  return call.args as ResizeArgs;
};

const asAttach = (call: RecordedCall): { terminalId: string; rect: { x: number; y: number; width: number; height: number } } | null => {
  if (call.cmd !== "plugin:gpu-terminal|gpu_terminal_attach" || !call.args) return null;

  // SAFETY: `gpu_terminal_attach` always passes `{ terminalId, rect }`.
  return call.args as { terminalId: string; rect: { x: number; y: number; width: number; height: number } };
};

const rpcResizes = (app: Parameters<typeof callsTo>[0]): Array<{ id: string; cols: number; rows: number }> => {
  // SAFETY: `terminal.resize` RPC params always have `{ id, cols, rows }`.
  return callsTo(app, "terminal.resize") as Array<{ id: string; cols: number; rows: number }>;
};

const resizeCallsFor = (calls: RecordedCall[], match: string): ResizeArgs[] =>
  calls.flatMap((call) => {
    const resized = asResize(call);

    return resized && resized.terminalId.includes(match) ? [resized] : [];
  });

afterEach(async () => {
  cleanup();
  await afterPaint();
  await settle();
  clearMocks();
  vi.restoreAllMocks();
});

describe("GT3 rail-switch layout/PTY sizing and glass-to-black flash", () => {
  it("gt3_fresh_rail_switch_never_sends_default_80x24_resize", async () => {
    const calls: RecordedCall[] = [];
    let releaseAttachB!: () => void;

    mockWindows("main");
    mockIPC((cmd, args) => {
      calls.push({ cmd, args });

      if (cmd === "plugin:gpu-terminal|gpu_terminal_attach") {
        // SAFETY: `gpu_terminal_attach` always passes `{ terminalId: string }`.
        const { terminalId } = args as { terminalId: string };

        if (terminalId.includes("t-b")) {
          return new Promise<null>(resolve => { releaseAttachB = () => resolve(null); });
        }
      }

      if (cmd === "plugin:gpu-terminal|gpu_terminal_set_rect") {
        // SAFETY: `gpu_terminal_set_rect` always passes `SetRectArgs`.
        const { rect } = args as SetRectArgs;

        return { cols: Math.max(2, Math.floor(rect.width / 10)), rows: Math.max(1, Math.floor(rect.height / 20)) };
      }

      return null;
    }, { shouldMockEvents: true });

    const { app, connected } = await connectFakeProject(
      [terminal("a", { terminal_id: "t-a" }), terminal("b", { terminal_id: "t-b" })],
      [info("t-a"), info("t-b")],
    );

    app.handlers["terminal.snapshot"] = () => ({
      cols: 120,
      rows: 40,
      after: 4,
      data: toBase64(new TextEncoder().encode("init")),
    });

    const factory = createNativeGpuEmulators(undefined, "/rail-80x24");

    const { container } = render(() => (
      <ToastHost>
        <ConnectedProjectContext value={connected}>
          <Pane createEmulator={factory} />
        </ConnectedProjectContext>
      </ToastHost>
    ));

    const host = container.querySelector<HTMLElement>(".pane-screen");

    if (!host) throw new Error("expected .pane-screen");

    mockRect(host, { x: 40, y: 38, width: 1200, height: 800 });

    connected.rail.select("a");
    flush();
    await waitFor(() => expect(host.dataset.gpuTerminal).toBe("true"));
    await waitFor(() => expect(resizeCallsFor(calls, "t-a").some(r => r.cols === 120 && r.rows === 40)).toBe(true));

    app.calls.length = 0;
    connected.rail.select("b");
    flush();
    await waitFor(() => expect(releaseAttachB).toBeDefined());
    await settle(25);

    expect(callsTo(app, "terminal.resize")).toEqual([]);

    releaseAttachB();

    await waitFor(() => expect(resizeCallsFor(calls, "t-b").some(r => r.cols === 120 && r.rows === 40)).toBe(true));
    expect(rpcResizes(app).filter(r => r.cols === 80 && r.rows === 24)).toEqual([]);

    const bResizes = resizeCallsFor(calls, "t-b");

    expect(bResizes.at(-1)).toMatchObject({ cols: 120, rows: 40 });
  });

  it("gt3_snapshot_after_fit_reflows_before_draining_live_output", async () => {
    const timeline: string[] = [];

    mockWindows("main");
    mockIPC((cmd, args) => {
      if (cmd === "plugin:gpu-terminal|gpu_terminal_set_rect") {
        // SAFETY: `gpu_terminal_set_rect` always passes `SetRectArgs`.
        const { rect } = args as SetRectArgs;

        return { cols: Math.max(2, Math.floor(rect.width / 10)), rows: Math.max(1, Math.floor(rect.height / 20)) };
      }

      if (cmd === "plugin:gpu-terminal|gpu_terminal_resize") {
        // SAFETY: `gpu_terminal_resize` always passes `ResizeArgs`.
        const { cols, rows } = args as ResizeArgs;

        timeline.push(`resize:${cols}x${rows}`);
      }

      if (cmd === "plugin:gpu-terminal|gpu_terminal_write") {
        // SAFETY: `gpu_terminal_write` always passes `WriteArgs`.
        const { bytes } = args as WriteArgs;

        timeline.push(`write:${new TextDecoder().decode(new Uint8Array(bytes))}`);
      }

      return null;
    }, { shouldMockEvents: true });

    const { app, connected } = await connectFakeProject([terminal("b", { terminal_id: "t-b" })], [info("t-b")]);
    let releaseSnapshot!: (value: { cols: number; rows: number; after: number; data: string }) => void;

    app.handlers["terminal.snapshot"] = () => new Promise(resolve => { releaseSnapshot = resolve; });

    const factory = createNativeGpuEmulators(undefined, "/snap-order");

    const { container } = render(() => (
      <ToastHost>
        <ConnectedProjectContext value={connected}>
          <Pane createEmulator={factory} />
        </ConnectedProjectContext>
      </ToastHost>
    ));

    const host = container.querySelector<HTMLElement>(".pane-screen");

    if (!host) throw new Error("expected .pane-screen");

    mockRect(host, { x: 40, y: 38, width: 1200, height: 800 });

    connected.rail.select("b");
    flush();

    await waitFor(() => expect(releaseSnapshot).toBeDefined());
    await waitFor(() => expect(timeline).toContain("resize:120x40"));

    await waitFor(() => expect(app.outputSubscriptions.some(s => s.id === "t-b")).toBe(true));

    app.emitOutput("t-b", "redraw-120x40");
    releaseSnapshot({
      cols: 80,
      rows: 24,
      after: 0,
      data: toBase64(new TextEncoder().encode("snap-80x24")),
    });

    await waitFor(() => expect(timeline).toContain("write:redraw-120x40"));

    const snapIdx = timeline.indexOf("write:snap-80x24");
    const reflowIdx = timeline.indexOf("resize:120x40", snapIdx + 1);
    const liveIdx = timeline.indexOf("write:redraw-120x40");

    expect(snapIdx).toBeGreaterThan(-1);
    expect(reflowIdx).toBeGreaterThan(snapIdx);
    expect(liveIdx).toBeGreaterThan(reflowIdx);
  });

  it("gt3_prepared_emulator_resizes_rust_engine_even_when_proposal_matches_estimate", async () => {
    const calls: RecordedCall[] = [];

    mockWindows("main");
    mockIPC((cmd, args) => {
      calls.push({ cmd, args });

      if (cmd === "plugin:gpu-terminal|gpu_terminal_set_rect") return { cols: 100, rows: 30 };

      return null;
    }, { shouldMockEvents: true });

    const host = document.createElement("div");

    host.className = "pane-screen";
    Object.defineProperty(host, "clientWidth", { value: 792, configurable: true });
    Object.defineProperty(host, "clientHeight", { value: 584, configurable: true });
    document.body.append(host);
    mockRect(host, { x: 0, y: 0, width: 792, height: 584 });

    const emulator = createNativeGpuEmulators(undefined, "/prep-engine")("t-prep");
    const prepare = emulator.prepare;

    if (!prepare) throw new Error("expected prepare");

    const prepared = await prepare(host);

    mockIPC((cmd, args) => {
      calls.push({ cmd, args });

      if (cmd === "plugin:gpu-terminal|gpu_terminal_set_rect") return prepared;

      return null;
    }, { shouldMockEvents: true });

    emulator.show(host, false);

    await waitFor(() => {
      const resizes = resizeCallsFor(calls, "t-prep");

      expect(resizes).toContainEqual({ terminalId: "/prep-engine::t-prep", ...prepared });
    });

    emulator.dispose();
    host.remove();
  });

  it("gt3_rail_switch_keeps_no_unbacked_transparent_hole_and_attaches_hidden", async () => {
    const calls: RecordedCall[] = [];
    const events: string[] = [];
    const setTimer = window.setTimeout.bind(window);

    // The restore's 150 ms reveal fallback shows B before its snapshot lands; a slow run must not trip it while the snapshot is held.
    // SAFETY: the stub keeps `setTimeout`'s call shape and returns a timer id.
    vi.spyOn(window, "setTimeout").mockImplementation(((handler: TimerHandler, ms?: number, ...rest: unknown[]) =>
      ms === 150 ? 0 : setTimer(handler, ms, ...rest)) as typeof window.setTimeout);
    let releaseSnapshotB!: (value: { cols: number; rows: number; after: number; data: string }) => void;

    mockWindows("main");
    mockIPC((cmd, args) => {
      calls.push({ cmd, args });

      if (cmd === "plugin:gpu-terminal|gpu_terminal_set_rect") {
        // SAFETY: `gpu_terminal_set_rect` always passes `SetRectArgs`.
        const payload = args as SetRectArgs;

        events.push(`set_rect:${payload.terminalId}:${payload.visible ? "show" : "hide"}`);

        return { cols: Math.max(2, Math.floor(payload.rect.width / 10)), rows: Math.max(1, Math.floor(payload.rect.height / 20)) };
      }

      if (cmd === "plugin:gpu-terminal|gpu_terminal_write") {
        // SAFETY: `gpu_terminal_write` always passes `WriteArgs`.
        const payload = args as WriteArgs;

        events.push(`write:${payload.terminalId}`);
      }

      return null;
    }, { shouldMockEvents: true });

    const { app, connected } = await connectFakeProject(
      [terminal("a", { terminal_id: "t-a" }), terminal("b", { terminal_id: "t-b" })],
      [info("t-a"), info("t-b")],
    );

    app.handlers["terminal.snapshot"] = (params) => {
      // SAFETY: `terminal.snapshot` always receives `{ id: string }`.
      const { id } = params as { id: string };

      if (id === "t-b") {
        return new Promise(resolve => { releaseSnapshotB = resolve; });
      }

      return { cols: 120, rows: 40, after: 1, data: toBase64(new TextEncoder().encode("A")) };
    };

    const factory = createNativeGpuEmulators(undefined, "/handoff");

    const { container } = render(() => (
      <ToastHost>
        <ConnectedProjectContext value={connected}>
          <Pane createEmulator={factory} />
        </ConnectedProjectContext>
      </ToastHost>
    ));

    const host = container.querySelector<HTMLElement>(".pane-screen");

    if (!host) throw new Error("expected .pane-screen");

    mockRect(host, { x: 40, y: 38, width: 1200, height: 800 });

    connected.rail.select("a");
    flush();
    await waitFor(() => expect(host.dataset.gpuTerminal).toBe("true"));
    await waitFor(() => expect(events).toContain("set_rect:/handoff::t-a:show"));

    const beforeSwitch = events.length;

    connected.rail.select("b");
    flush();
    await waitFor(() => expect(releaseSnapshotB).toBeDefined());
    await settle(25);

    const attachB = calls.map(asAttach).find(a => a?.terminalId === "/handoff::t-b");

    expect(attachB).toMatchObject({
      terminalId: "/handoff::t-b",
      rect: { x: 0, y: 0, width: 0, height: 0 },
    });

    const duringRestore = events.slice(beforeSwitch);

    expect(duringRestore).not.toContain("set_rect:/handoff::t-b:show");
    expect(duringRestore).not.toContain("set_rect:/handoff::t-a:hide");
    expect(host.dataset.gpuTerminal).toBe("true");

    releaseSnapshotB({ cols: 120, rows: 40, after: 2, data: toBase64(new TextEncoder().encode("B")) });

    await waitFor(() => expect(events.slice(beforeSwitch)).toContain("set_rect:/handoff::t-a:hide"));

    const switchEvents = events.slice(beforeSwitch);
    const writeBIdx = switchEvents.indexOf("write:/handoff::t-b");
    const showBIdx = switchEvents.indexOf("set_rect:/handoff::t-b:show");
    const hideAIdx = switchEvents.indexOf("set_rect:/handoff::t-a:hide");

    expect(writeBIdx).toBeGreaterThan(-1);
    expect(showBIdx).toBeGreaterThan(writeBIdx);
    expect(hideAIdx).toBeGreaterThan(showBIdx);
    expect(host.dataset.gpuTerminal).toBe("true");
  });

  it("gt3_first_show_from_opaque_host_keeps_hole_closed_until_native_visible", async () => {
    let releaseSetRect!: () => void;

    mockWindows("main");
    mockIPC((cmd) => {
      if (cmd === "plugin:gpu-terminal|gpu_terminal_set_rect") {
        return new Promise<{ cols: number; rows: number }>(resolve => {
          releaseSetRect = () => resolve({ cols: 90, rows: 30 });
        });
      }

      return null;
    }, { shouldMockEvents: true });

    const host = document.createElement("div");

    host.className = "pane-screen";
    document.body.append(host);
    mockRect(host, { x: 40, y: 38, width: 900, height: 600 });

    const emulator = createNativeGpuEmulators(undefined, "/opaque-first")("t-first");

    await emulator.ready;
    emulator.show(host, false);
    await waitFor(() => expect(releaseSetRect).toBeDefined());

    expect(host.dataset.gpuTerminal).toBeUndefined();

    releaseSetRect();
    await waitFor(() => expect(host.dataset.gpuTerminal).toBe("true"));

    emulator.dispose();
    host.remove();
  });

  it("gt3_warm_parked_rail_switch_fits_immediately_after_pane_resize", async () => {
    const calls: RecordedCall[] = [];
    let currentRect = { x: 40, y: 38, width: 800, height: 600 };
    let delayRevealA = false;

    mockWindows("main");
    mockIPC((cmd, args) => {
      calls.push({ cmd, args });

      if (cmd === "plugin:gpu-terminal|gpu_terminal_set_rect") {
        // SAFETY: `gpu_terminal_set_rect` always passes `SetRectArgs`.
        const { terminalId, rect } = args as SetRectArgs;
        const proposed = { cols: Math.max(2, Math.floor(rect.width / 10)), rows: Math.max(1, Math.floor(rect.height / 20)) };

        if (delayRevealA && terminalId.includes("t-a") && rect.width === 1200) {
          return new Promise(resolve => setTimeout(() => resolve(proposed), 25));
        }

        return proposed;
      }

      return null;
    }, { shouldMockEvents: true });

    const { app, connected } = await connectFakeProject(
      [terminal("a", { terminal_id: "t-a" }), terminal("b", { terminal_id: "t-b" })],
      [info("t-a"), info("t-b")],
    );

    app.handlers["terminal.snapshot"] = () => ({ cols: 80, rows: 30, after: 1, data: "" });
    app.handlers["terminal.catchUp"] = () => ({ kind: "contiguous", id: "t-a", incarnation: "inc-a", from: 1, after: 1, data: "" });

    const factory = createNativeGpuEmulators(undefined, "/warm-resize");

    const { container } = render(() => (
      <ToastHost>
        <ConnectedProjectContext value={connected}>
          <Pane createEmulator={factory} />
        </ConnectedProjectContext>
      </ToastHost>
    ));

    const host = container.querySelector<HTMLElement>(".pane-screen");

    if (!host) throw new Error("expected .pane-screen");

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
    await waitFor(() => expect(resizeCallsFor(calls, "t-a").some(r => r.cols === 80 && r.rows === 30)).toBe(true));

    connected.rail.select("b");
    flush();
    await waitFor(() => expect(resizeCallsFor(calls, "t-b").some(r => r.cols === 80 && r.rows === 30)).toBe(true));

    currentRect = { x: 40, y: 38, width: 1200, height: 800 };
    delayRevealA = true;
    app.calls.length = 0;

    connected.rail.select("a");
    flush();

    await waitFor(() => expect(rpcResizes(app).at(-1)).toEqual({ id: "t-a", cols: 120, rows: 40 }));
    expect(rpcResizes(app).filter(r => r.id === "t-a" && r.cols === 80 && r.rows === 30)).toEqual([]);
  });
  it("gt3_native_hide_waits_until_the_closed_hole_has_painted", async () => {
    const frames = countFrames();
    const hides: Array<{ frame: number; flag: string | undefined }> = [];
    let host: HTMLElement | null = null;
    let flagClosedAt: number | null = null;

    mockWindows("main");
    mockIPC((cmd, args) => {
      if (cmd === "plugin:gpu-terminal|gpu_terminal_set_rect") {
        // SAFETY: `gpu_terminal_set_rect` always passes `SetRectArgs`.
        const payload = args as SetRectArgs;

        if (!payload.visible && payload.terminalId.includes("t-a")) hides.push({ frame: frames.frame, flag: host?.dataset.gpuTerminal });

        return { cols: 100, rows: 30 };
      }

      return null;
    }, { shouldMockEvents: true });

    const { app, connected } = await connectFakeProject(
      [terminal("a", { terminal_id: "t-a" }), workstream("w")],
      [info("t-a")],
    );

    app.handlers["terminal.snapshot"] = () => ({ cols: 100, rows: 30, after: 1, data: "" });

    const { container } = render(() => (
      <ToastHost>
        <ConnectedProjectContext value={connected}>
          <Pane createEmulator={createNativeGpuEmulators(undefined, "/paint")} />
        </ConnectedProjectContext>
      </ToastHost>
    ));

    const screen = container.querySelector<HTMLElement>(".pane-screen");

    if (!screen) throw new Error("expected .pane-screen");

    host = screen;
    mockRect(screen, { x: 40, y: 38, width: 1200, height: 800 });
    connected.rail.select("a");
    flush();
    await waitFor(() => expect(screen.dataset.gpuTerminal).toBe("true"));
    hides.length = 0;

    new MutationObserver(() => { if (screen.dataset.gpuTerminal === undefined) flagClosedAt ??= frames.frame; })
      .observe(screen, { attributes: true, attributeFilter: ["data-gpu-terminal"] });
    connected.rail.select("w");
    flush();
    await waitFor(() => expect(hides).toHaveLength(1));
    frames.stopped = true;

    const [hide] = hides;

    expect(hide?.flag).toBeUndefined();
    expect(flagClosedAt).not.toBeNull();
    expect((hide?.frame ?? 0) - (flagClosedAt ?? 0)).toBeGreaterThanOrEqual(2);
  });

  it("gt3_shown_surface_detaches_only_after_its_hole_has_painted", async () => {
    const frames = countFrames();
    const detaches: number[] = [];

    mockWindows("main");
    mockIPC((cmd) => {
      if (cmd === "plugin:gpu-terminal|gpu_terminal_set_rect") return { cols: 90, rows: 30 };

      if (cmd === "plugin:gpu-terminal|gpu_terminal_detach") detaches.push(frames.frame);

      return null;
    }, { shouldMockEvents: true });

    const host = document.createElement("div");

    host.className = "pane-screen";
    document.body.append(host);
    mockRect(host, { x: 40, y: 38, width: 900, height: 600 });

    const emulator = createNativeGpuEmulators(undefined, "/detach-paint")("t-detach");

    await emulator.ready;
    emulator.show(host, false);
    await waitFor(() => expect(host.dataset.gpuTerminal).toBe("true"));

    const disposedAt = frames.frame;

    emulator.dispose();
    expect(host.dataset.gpuTerminal).toBeUndefined();
    await waitFor(() => expect(detaches).toHaveLength(1));
    frames.stopped = true;

    expect(detaches.map(frame => frame - disposedAt >= 2)).toEqual([true]);
    host.remove();
  });
});
