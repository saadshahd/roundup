import { clearMocks, mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import type { InvokeArgs } from "@tauri-apps/api/core";
import { cleanup, waitFor } from "@solidjs/testing-library";
import { createRoot } from "solid-js";
import { afterEach, expect, it, vi } from "vitest";
import { info } from "../testing/nodes";
import { createNativeGpuEmulators } from "./nativeEmulator";
import { afterPaint } from "./nativeSurfaceGeometry";
import { connectFakeProject } from "./paneHarness";
import { createScreens, MAX_LIVE_EMULATORS } from "./screens";

const settle = () => new Promise<void>(resolve => setTimeout(resolve, 0));

afterEach(async () => {
  cleanup();
  await afterPaint();
  clearMocks();
  vi.restoreAllMocks();
  document.body.innerHTML = "";
});

it("u8892k_thirty_agent_switches_leave_no_surface_id_without_an_emulator", async () => {
  const attached = new Map<string, number>();

  const bump = (args: InvokeArgs | undefined, by: number) => {
    const terminalId = args && "terminalId" in args ? String(args.terminalId) : "";

    attached.set(terminalId, (attached.get(terminalId) ?? 0) + by);
  };

  let attaches = 0;
  let detaches = 0;

  mockWindows("main");
  mockIPC((cmd, args) => {
    if (cmd === "plugin:gpu-terminal|gpu_terminal_attach") {
      attaches += 1;
      bump(args, 1);
    }

    if (cmd === "plugin:gpu-terminal|gpu_terminal_detach") {
      detaches += 1;
      bump(args, -1);
    }

    if (cmd === "plugin:gpu-terminal|gpu_terminal_set_rect") return { cols: 80, rows: 20 };

    return null;
  }, { shouldMockEvents: true });

  const rect = { x: 40, y: 60, width: 800, height: 400, top: 60, left: 40, right: 840, bottom: 460 };

  const projects = await Promise.all([0, 1, 2].map(async (project) => {
    const ids = Array.from({ length: 6 }, (_, at) => `p${project}t${at}`);
    const { connected } = await connectFakeProject([], ids.map(id => info(id)));
    const screens = createRoot(() => createScreens(connected, createNativeGpuEmulators()));
    const host = document.createElement("div");

    document.body.append(host);
    vi.spyOn(host, "getBoundingClientRect").mockReturnValue({ ...rect, toJSON: () => rect });

    return { ids, screens, host };
  }));

  const outstanding = () => [...attached].flatMap(([id, count]) => (count > 0 ? [id] : []));
  let shown: { screens: (typeof projects)[number]["screens"]; id: string } | undefined;

  for (let step = 0; step < 30; step += 1) {
    const project = projects[step % 3];
    const id = project?.ids[Math.floor(step / 3) % project.ids.length];

    if (!project || !id) throw new Error("no project");

    const { screens, host } = project;

    shown?.screens.hide(shown.id);
    screens.show(id, host);
    shown = { screens, id };
    await settle();
    await settle();
    expect(outstanding().length).toBeLessThanOrEqual(MAX_LIVE_EMULATORS * projects.length);
  }

  for (const { screens } of projects) screens.dispose();
  await waitFor(() => expect(outstanding()).toEqual([]));
  expect(detaches).toBe(attaches);
});
