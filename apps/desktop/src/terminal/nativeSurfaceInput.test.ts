import { clearMocks, mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import { afterEach, describe, expect, it } from "vitest";
import { sentinelKeyBytes } from "./nativeSurfaceInput";
import { createNativeCaller, type GpuMousePayload } from "./nativeProtocol";

const scrollPayload = (deltaY: number): GpuMousePayload => ({
  terminalId: "t-1",
  action: "scroll",
  button: null,
  clickCount: null,
  x: 1,
  y: 1,
  shift: false,
  control: false,
  option: false,
  command: false,
  deltaX: 0,
  deltaY,
  precise: true,
  deltaMode: 0,
});

describe("GT19a", () => {
  afterEach(() => clearMocks());

  it("gt19a_queued_scroll_never_runs_after_scroll_to_bottom", async () => {
    const ran: string[] = [];
    let release: () => void = () => {};

    const gate = new Promise<void>((resolve) => { release = resolve; });

    mockWindows("main");
    mockIPC((cmd) => {
      const name = cmd.replace("plugin:gpu-terminal|", "");

      ran.push(name);

      if (name === "gpu_terminal_set_rect") return gate;

      return undefined;
    });

    const caller = createNativeCaller();
    const rect = { x: 0, y: 0, width: 10, height: 10 };

    void caller.call("gpu_terminal_set_rect", { terminalId: "t-1", rect, dpr: 1, visible: true }).catch(() => {});
    const stale = caller.call("gpu_terminal_mouse", { mouse: scrollPayload(5) });

    caller.dropQueuedScrolls();
    caller.fire("gpu_terminal_scroll_to_bottom", { terminalId: "t-1" });
    const fresh = caller.call("gpu_terminal_mouse", { mouse: scrollPayload(7) });

    release();
    await Promise.all([stale, fresh]);

    expect(ran).toEqual(["gpu_terminal_set_rect", "gpu_terminal_scroll_to_bottom", "gpu_terminal_mouse"]);
  });
});

describe("GT21", () => {
  const press = (key: string, init: KeyboardEventInit = {}) =>
    sentinelKeyBytes(new KeyboardEvent("keydown", { key, ctrlKey: true, ...init }));

  it("gt21_ctrl_chords_send_the_xterm_control_byte", () => {
    expect(press("a")).toBe("\x01");
    expect(press("[")).toBe("\x1b");
    expect(press("_")).toBe("\x1f");
    expect(press(" ")).toBe("\x00");
    expect(press("2")).toBe("\x00");
    expect(press("3")).toBe("\x1b");
    expect(press("4")).toBe("\x1c");
    expect(press("5")).toBe("\x1d");
    expect(press("6")).toBe("\x1e");
    expect(press("7")).toBe("\x1f");
    expect(press("8")).toBe("\x7f");
    expect(press("/")).toBe("\x1f");
    expect(press("?")).toBe("\x7f");
    expect(press("1")).toBeNull();
    expect(press("a", { altKey: true })).toBeNull();
    expect(press(" ", { metaKey: true })).toBeNull();
  });
});

describe("GN3", () => {
  it("gn3_sentinel_shift_enter_and_arrows_keep_shift", () => {
    const press = (key: string, init: KeyboardEventInit = {}) =>
      sentinelKeyBytes(new KeyboardEvent("keydown", { key, shiftKey: true, ...init }));

    expect(press("Enter")).toBe("\x1b\r");
    expect(press("ArrowUp")).toBe("\x1b[1;2A");
    expect(press("ArrowDown")).toBe("\x1b[1;2B");
    expect(press("ArrowRight")).toBe("\x1b[1;2C");
    expect(press("ArrowLeft")).toBe("\x1b[1;2D");
    expect(press("Tab")).toBe("\x1b[Z");
    expect(press("Enter", { shiftKey: false })).toBe("\r");
    expect(press("ArrowUp", { shiftKey: false })).toBe("\x1b[A");
  });
});
