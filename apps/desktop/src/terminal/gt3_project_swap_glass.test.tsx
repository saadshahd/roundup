import { clearMocks, mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import { cleanup, render, waitFor } from "@solidjs/testing-library";
import { createSignal, flush, useContext } from "solid-js";
import { afterEach, describe, expect, it, vi } from "vitest";
import { ToastQueueContext } from "../ink/messageToast";
import { info, terminal } from "../testing/nodes";
import { ToastHost } from "../testing/toastHost";
import { createNativeGpuEmulators } from "./nativeEmulator";
import { afterPaint } from "./nativeSurfaceGeometry";
import { connectFakeProject } from "./paneHarness";
import { createProjectPanes } from "./ProjectPanes";

type SetRectArgs = { terminalId: string; visible: boolean };

type PendingReveal = { release: (() => void) | null };

const RECT = { x: 40, y: 38, width: 1200, height: 800 };

const FITTED = { cols: 100, rows: 30 };

afterEach(async () => {
  cleanup();
  await afterPaint();
  clearMocks();
  vi.restoreAllMocks();
});

const frames = (count: number): Promise<void> =>
  count <= 0
    ? Promise.resolve()
    : new Promise((resolve) =>
        requestAnimationFrame(() => void frames(count - 1).then(resolve)),
      );

const swapBack = async (failIncomingShow: boolean) => {
  const events: string[] = [];
  let delayReveal = false;
  const pending: PendingReveal = { release: null };

  mockWindows("main");
  mockIPC(
    (cmd, args) => {
      if (cmd !== "plugin:gpu-terminal|gpu_terminal_set_rect") return null;

      // SAFETY: `gpu_terminal_set_rect` always passes `SetRectArgs`.
      const { terminalId, visible } = args as SetRectArgs;

      events.push(`${visible ? "show" : "hide"} ${terminalId}`);

      if (visible && delayReveal && failIncomingShow) {
        return Promise.reject(new Error("show failed"));
      }

      if (visible && delayReveal) {
        return new Promise((resolve) => {
          pending.release = () => {
            events.push(`shown ${terminalId}`);
            resolve(FITTED);
          };
        });
      }

      return FITTED;
    },
    { shouldMockEvents: true },
  );

  const a = await connectFakeProject(
    [terminal("a", { terminal_id: "1" })],
    [info("1")],
    0,
    () => null,
    { name: "A", path: "/A" },
  );

  const b = await connectFakeProject(
    [terminal("b", { terminal_id: "1" })],
    [info("1")],
    0,
    () => null,
    { name: "B", path: "/B" },
  );

  a.connected.rail.select("a");
  b.connected.rail.select("b");

  const [active, setActive] = createSignal<string | null>("/A");

  const byPath = new Map([
    ["/A", a.connected],
    ["/B", b.connected],
  ]);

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

  const { container } = render(() => (
    <ToastHost>
      <Panes />
    </ToastHost>
  ));

  const screenOf = (path: string) =>
    waitFor(
      () =>
        container.querySelector<HTMLElement>(
          `.pane-host[data-path="${path}"] .pane-screen`,
        ) ?? Promise.reject(new Error(path)),
    );

  const show = async (path: string): Promise<void> => {
    setActive(path);
    flush();

    const screen = await screenOf(path);

    vi.spyOn(screen, "getBoundingClientRect").mockReturnValue({
      ...RECT,
      top: RECT.y,
      left: RECT.x,
      right: RECT.x + RECT.width,
      bottom: RECT.y + RECT.height,
      toJSON: () => RECT,
    });
    window.dispatchEvent(new Event("resize"));
    await waitFor(() => expect(screen.dataset.gpuTerminal).toBe("true"));
  };

  await show("/A");
  await show("/B");
  await frames(3);

  const outgoing = events
    .findLast((event) => event.startsWith("show"))
    ?.split(" ")[1];

  events.length = 0;
  delayReveal = true;
  setActive("/A");
  flush();

  return { events, pending, outgoing };
};

describe("GT3 Project swap", () => {
  it("gt3_project_swap_keeps_the_outgoing_centre_until_the_incoming_centre_shows", async () => {
    const { events, pending, outgoing } = await swapBack(false);

    await waitFor(() => expect(pending.release).not.toBeNull());
    await frames(6);

    expect(events).not.toContain(`hide ${outgoing}`);

    pending.release?.();
    await waitFor(() => expect(events).toContain(`hide ${outgoing}`));
    expect(events.indexOf(`hide ${outgoing}`)).toBeGreaterThan(
      events.findIndex((event) => event.startsWith("shown")),
    );
  });

  it("gt3d_project_swap_hides_the_outgoing_centre_when_the_incoming_show_rejects", async () => {
    vi.spyOn(console, "error").mockImplementation(() => {});

    const { events, outgoing } = await swapBack(true);

    await waitFor(() => expect(events).toContain(`hide ${outgoing}`));
    await frames(6);

    expect(events.filter((event) => event === `hide ${outgoing}`)).toHaveLength(
      1,
    );
  });
});
