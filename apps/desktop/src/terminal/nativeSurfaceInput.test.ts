import { clearMocks, mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import { afterEach, describe, expect, it } from "vitest";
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
