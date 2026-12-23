import { clearMocks, mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import type { InvokeArgs } from "@tauri-apps/api/core";
import { emit } from "@tauri-apps/api/event";
import type { RailNode } from "@contracts/agent/RailNode";
import { cleanup, render, screen, waitFor } from "@solidjs/testing-library";
import { flush } from "solid-js";
import { afterEach, expect, it, vi } from "vitest";
import { ConnectedProjectContext } from "../state/connectedProject";
import { node, info, event } from "../testing/nodes";
import { ToastHost } from "../testing/toastHost";
import { createNativeGpuEmulators } from "./nativeEmulator";
import { Pane } from "./Pane";
import { callsTo, connectFakeProject, mountPane } from "./paneHarness";
import type { PlayLine } from "./playLines";

afterEach(() => {
  cleanup();
  clearMocks();
  vi.restoreAllMocks();
});

const FIRST = "cargo build";

const SECOND = "cargo test";

const mockRect = (element: HTMLElement, rect: { x: number; y: number; width: number; height: number }) =>
  vi.spyOn(element, "getBoundingClientRect").mockReturnValue({
    ...rect,
    top: rect.y,
    left: rect.x,
    right: rect.x + rect.width,
    bottom: rect.y + rect.height,
    toJSON: () => rect,
  });

const mountGpuPane = async (opts: {
  nodes: RailNode[];
  terminals: ReturnType<typeof info>[];
  playLines: (args: InvokeArgs | undefined) => PlayLine[];
}) => {
  const ipcCalls: { cmd: string; args: InvokeArgs | undefined }[] = [];

  mockWindows("main");
  mockIPC((cmd, args) => {
    ipcCalls.push({ cmd, args });

    if (cmd === "plugin:gpu-terminal|gpu_terminal_set_rect") return { cols: 80, rows: 30 };

    if (cmd === "plugin:gpu-terminal|gpu_terminal_play_lines") return opts.playLines(args);

    return null;
  }, { shouldMockEvents: true });

  vi.stubGlobal("matchMedia", () => ({ matches: false, addListener() {}, removeListener() {}, addEventListener() {}, removeEventListener() {} }));

  const { app, connected } = await connectFakeProject(opts.nodes, opts.terminals);
  const factory = createNativeGpuEmulators(undefined, `/playmarks-${Math.random().toString(36).slice(2)}`);

  const { container } = render(() => (
    <ToastHost>
      <ConnectedProjectContext value={connected}>
        <Pane createEmulator={factory} />
      </ConnectedProjectContext>
    </ToastHost>
  ));

  return { app, connected, container, ipcCalls };
};

it("oc8788e_a_terminal_frame_asks_nothing_and_an_event_updates_the_marks", async () => {
  const mounted = await mountPane([node("a")], [info("t-a")]);

  mounted.app.handlers["agent.printedCommands"] = () => ({ commands: [FIRST] });
  mounted.connected.rail.select("a");
  flush();

  const emulator = await vi.waitFor(() => {
    const found = mounted.emulators.get("t-a");

    expect(found?.onFrame).toBeDefined();

    // SAFETY: the expectation above fails the poll until the emulator exists.
    return found as NonNullable<typeof found>;
  });

  emulator.screenLines = [FIRST, SECOND];
  await waitFor(() => { emulator.frame(); flush(); expect(screen.queryAllByRole("button", { name: `Run ${FIRST}` })).toHaveLength(1); });

  const asked = callsTo(mounted.app, "agent.printedCommands").length;

  const now = Date.now();

  vi.spyOn(Date, "now").mockReturnValue(now + 60_000);

  for (let frame = 0; frame < 5; frame += 1) emulator.frame();
  expect(callsTo(mounted.app, "agent.printedCommands")).toHaveLength(asked);
  expect(screen.queryAllByRole("button", { name: `Run ${SECOND}` })).toHaveLength(0);

  mounted.app.emit(event({ name: "agent.printedCommands", data: { id: "a", commands: [FIRST, SECOND] } }));
  await waitFor(() => { emulator.frame(); flush(); expect(screen.queryAllByRole("button", { name: `Run ${SECOND}` })).toHaveLength(1); });
  expect(callsTo(mounted.app, "agent.printedCommands")).toHaveLength(asked);
});

it("gt7_hovering_a_gpui_command_row_shows_its_play_mark", async () => {
  const mounted = await mountGpuPane({
    nodes: [node("a")],
    terminals: [info("t-a")],
    playLines: () => [{ row: 5, column: 2, span: 1, command: FIRST }],
  });

  mounted.app.handlers["agent.printedCommands"] = () => ({ commands: [FIRST], read_at: 1_700_000_000 });
  mounted.connected.rail.select("a");
  flush();

  const host = mounted.container.querySelector<HTMLElement>(".pane-screen");
  const body = mounted.container.querySelector<HTMLElement>(".pane-body");

  if (!host || !body) throw new Error("expected .pane-screen and .pane-body");

  mockRect(host, { x: 0, y: 0, width: 800, height: 600 });

  const surface = await waitFor(() => {
    const found = host.querySelector<HTMLElement>(".gpu-terminal-surface");

    if (!found) throw new Error("expected .gpu-terminal-surface");

    return found;
  });

  mockRect(surface, { x: 8, y: 32, width: 784, height: 568 });

  const attachCall = await waitFor(() => {
    const found = mounted.ipcCalls.find(call => call.cmd === "plugin:gpu-terminal|gpu_terminal_attach");

    if (!found) throw new Error("expected gpu_terminal_attach");

    return found;
  });

  // SAFETY: `gpu_terminal_attach` always passes `{ terminalId: string }`.
  const surfaceId = (attachCall.args as { terminalId: string }).terminalId;

  await emit("gpu-terminal:rows", { terminalId: surfaceId, height: 19, count: 30, cursor: 5, cellWidth: 8 });
  await emit("gpu-terminal:frame", { terminalId: surfaceId });

  const mark = await waitFor(() => screen.getByRole("button", { name: `Run ${FIRST}` }));

  body.dispatchEvent(new MouseEvent("mousemove", { clientX: 120, clientY: 16, bubbles: true }));
  flush();
  expect(mark.hasAttribute("data-shown")).toBe(false);

  body.dispatchEvent(new MouseEvent("mousemove", { clientX: 120, clientY: 32 + 3 + 3 * 19 + 9, bubbles: true }));
  flush();
  expect(mark.hasAttribute("data-shown")).toBe(false);

  body.dispatchEvent(new MouseEvent("mousemove", { clientX: 120, clientY: 32 + 3 + 5 * 19 + 9, bubbles: true }));
  flush();
  expect(mark.hasAttribute("data-shown")).toBe(true);
});

it("gt7_clicking_a_gpui_play_mark_runs_the_command_without_forwarding_mouse_to_surface", async () => {
  const mounted = await mountGpuPane({
    nodes: [node("a")],
    terminals: [info("t-a")],
    playLines: () => [{ row: 5, column: 2, span: 1, command: FIRST }],
  });

  mounted.app.handlers["agent.printedCommands"] = () => ({ commands: [FIRST] });
  mounted.app.handlers["agent.runPrinted"] = () => ({ terminal_id: "t-shell" });
  const reveal = vi.fn();

  mounted.connected.rail.revealTerminal = reveal;
  mounted.connected.rail.select("a");
  flush();

  const host = mounted.container.querySelector<HTMLElement>(".pane-screen");

  if (!host) throw new Error("expected .pane-screen");

  mockRect(host, { x: 0, y: 0, width: 800, height: 600 });

  const surface = await waitFor(() => {
    const found = host.querySelector<HTMLElement>(".gpu-terminal-surface");

    if (!found) throw new Error("expected .gpu-terminal-surface");

    return found;
  });

  mockRect(surface, { x: 8, y: 32, width: 784, height: 568 });

  const attachCall = await waitFor(() => {
    const found = mounted.ipcCalls.find(call => call.cmd === "plugin:gpu-terminal|gpu_terminal_attach");

    if (!found) throw new Error("expected gpu_terminal_attach");

    return found;
  });

  // SAFETY: `gpu_terminal_attach` always passes `{ terminalId: string }`.
  const surfaceId = (attachCall.args as { terminalId: string }).terminalId;

  await emit("gpu-terminal:rows", { terminalId: surfaceId, height: 19, count: 30, cursor: 5, cellWidth: 8 });
  await emit("gpu-terminal:frame", { terminalId: surfaceId });

  const mark = await waitFor(() => screen.getByRole("button", { name: `Run ${FIRST}` }));

  mark.dispatchEvent(new PointerEvent("pointerdown", { clientX: 750, clientY: 139, button: 0, bubbles: true }));
  mark.click();

  await waitFor(() => expect(callsTo(mounted.app, "agent.runPrinted")).toEqual([{ id: "a", command: FIRST }]));
  expect(reveal).toHaveBeenCalledExactlyOnceWith("t-shell");
  expect(mounted.ipcCalls.filter(call => call.cmd === "plugin:gpu-terminal|gpu_terminal_mouse")).toHaveLength(0);

  await waitFor(() => expect(mounted.ipcCalls.findLast(call => call.cmd === "plugin:gpu-terminal|gpu_terminal_set_rect")?.args).toMatchObject({ visible: true }));
  surface.dispatchEvent(new PointerEvent("pointerdown", { clientX: 120, clientY: 139, button: 0, bubbles: true }));
  await waitFor(() => expect(mounted.ipcCalls.filter(call => call.cmd === "plugin:gpu-terminal|gpu_terminal_mouse")).toHaveLength(1));
});

it("gt7_unmounted_play_marks_stop_querying_play_lines_on_parked_gpui_terminal", async () => {
  const mounted = await mountGpuPane({
    nodes: [node("a"), node("b")],
    terminals: [info("t-a"), info("t-b")],
    playLines: (args) => {
      // SAFETY: `gpu_terminal_play_lines` passes `{ printed: string[] }`.
      const printed = (args as { printed: string[] }).printed;

      return printed.map((command, row) => ({ row, column: 2, span: 1, command }));
    },
  });

  mounted.app.handlers["agent.printedCommands"] = ({ id }) => ({ commands: id === "a" ? [FIRST] : [] });
  mounted.connected.rail.select("a");
  flush();

  const host = mounted.container.querySelector<HTMLElement>(".pane-screen");

  if (!host) throw new Error("expected .pane-screen");

  mockRect(host, { x: 0, y: 0, width: 800, height: 600 });

  const attachCall = await waitFor(() => {
    const found = mounted.ipcCalls.find(call => call.cmd === "plugin:gpu-terminal|gpu_terminal_attach");

    if (!found) throw new Error("expected gpu_terminal_attach");

    return found;
  });

  // SAFETY: `gpu_terminal_attach` always passes `{ terminalId: string }`.
  const surfaceIdA = (attachCall.args as { terminalId: string }).terminalId;

  await emit("gpu-terminal:frame", { terminalId: surfaceIdA });
  await waitFor(() => expect(screen.queryAllByRole("button", { name: `Run ${FIRST}` })).toHaveLength(1));

  mounted.connected.rail.select("b");
  flush();
  await waitFor(() => expect(screen.queryAllByRole("button", { name: `Run ${FIRST}` })).toHaveLength(0));

  mounted.connected.rail.select("a");
  flush();
  mounted.app.emit(event({ name: "agent.printedCommands", data: { id: "a", commands: [FIRST, SECOND] } }));
  await waitFor(() => expect(screen.queryAllByRole("button", { name: `Run ${SECOND}` })).toHaveLength(1));

  const playCallsBefore = mounted.ipcCalls.filter(call => call.cmd === "plugin:gpu-terminal|gpu_terminal_play_lines").length;

  await emit("gpu-terminal:frame", { terminalId: surfaceIdA });
  await waitFor(() => expect(mounted.ipcCalls.filter(call => call.cmd === "plugin:gpu-terminal|gpu_terminal_play_lines").length).toBeGreaterThan(playCallsBefore));
  await new Promise<void>(resolve => setTimeout(resolve, 10));

  const added = mounted.ipcCalls
    .filter(call => call.cmd === "plugin:gpu-terminal|gpu_terminal_play_lines")
    .slice(playCallsBefore)
    .map(call => {
      // SAFETY: `gpu_terminal_play_lines` always passes `{ printed: string[] }`.
      return (call.args as { printed: string[] }).printed;
    });

  expect(added).toEqual([[FIRST, SECOND]]);
});

it("gt7_play_lines_retries_after_ipc_failure_and_clears_when_printed_empties", async () => {
  let attempts = 0;

  mockWindows("main");
  mockIPC((cmd) => {
    if (cmd === "plugin:gpu-terminal|gpu_terminal_play_lines") {
      attempts += 1;

      if (attempts === 1) return Promise.reject(new Error("session not ready"));

      return [{ row: 2, column: 2, span: 1, command: FIRST }];
    }

    return null;
  }, { shouldMockEvents: true });

  vi.spyOn(console, "error").mockImplementation(() => {});
  const emulator = createNativeGpuEmulators(undefined, "/play-lines-retry")("t-retry");

  await emulator.ready;

  expect(emulator.playLines?.([FIRST])).toEqual([]);
  await waitFor(() => expect(attempts).toBe(1));
  await new Promise<void>(resolve => setTimeout(resolve, 10));

  emulator.playLines?.([FIRST]);
  await waitFor(() => expect(emulator.playLines?.([FIRST])).toEqual([{ row: 2, column: 2, span: 1, command: FIRST }]));
  expect(attempts).toBe(2);

  expect(emulator.playLines?.([])).toEqual([]);
  emulator.playLines?.([FIRST]);
  await waitFor(() => expect(attempts).toBe(3));

  emulator.dispose();
});
