import { clearMocks } from "@tauri-apps/api/mocks";
import { cleanup, render, waitFor } from "@solidjs/testing-library";
import { flush } from "solid-js";
import { afterEach, describe, expect, it, vi } from "vitest";
import { ConnectedProjectContext } from "../state/connectedProject";
import { info, terminal } from "../testing/nodes";
import { ToastHost } from "../testing/toastHost";
import { createNativeGpuEmulators } from "./nativeEmulator";
import { afterPaint } from "./nativeSurfaceGeometry";
import { Pane } from "./Pane";
import { connectFakeProject } from "./paneHarness";
import { mockRect, nextFrame, setupMockIpc, settle } from "../testing/nativeEmulatorHarness";

afterEach(async () => {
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

describe("NativeEmulator hide and show", () => {
  it("fp11555e_showing_a_hidden_gpu_terminal_replays_no_snapshot", async () => {
    const ipc = setupMockIpc();

    vi.stubGlobal("devicePixelRatio", 2);

    const { connected } = await connectFakeProject([terminal("a")], [info("t-a")]);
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

    mockRect(host, { x: 200, y: 38, width: 800, height: 600 });
    connected.rail.select("a");
    flush();
    await waitFor(() => expect(host.dataset.gpuTerminal).toBe("true"));
    await settle();
    expect(ipc.forCmd("gpu_terminal_set_rect").at(-1)?.args).toMatchObject({ visible: true });

    const attaches = ipc.forCmd("gpu_terminal_attach").length;
    const resets = ipc.forCmd("gpu_terminal_reset").length;
    const writes = ipc.forCmd("gpu_terminal_write").length;

    connected.showView("changes");
    flush();
    await nextFrame();
    await waitFor(() => expect(ipc.forCmd("gpu_terminal_set_rect").at(-1)?.args).toMatchObject({ visible: false }));

    connected.hideView("changes");
    flush();
    await nextFrame();
    await waitFor(() => expect(ipc.forCmd("gpu_terminal_set_rect").at(-1)?.args).toMatchObject({ visible: true }));
    await settle();

    expect(ipc.forCmd("gpu_terminal_attach")).toHaveLength(attaches);
    expect(ipc.forCmd("gpu_terminal_reset")).toHaveLength(resets);
    expect(ipc.forCmd("gpu_terminal_write")).toHaveLength(writes);
    expect(ipc.forCmd("gpu_terminal_detach")).toHaveLength(0);
  });
});
