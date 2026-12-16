import { cleanup, render } from "@solidjs/testing-library";
import { createSignal, flush } from "solid-js";
import { afterEach, expect, it } from "vitest";
import { focusTarget } from "../keys/focus";
import { captureEvery, liveOwnerConflicts } from "../keys/registry";
import { ToastHost } from "../testing/toastHost";
import { info, terminal } from "../testing/nodes";
import type { ConnectedProject } from "../state/connectedProject";
import { connectFakeProject, fakeEmulators } from "./paneHarness";
import { createProjectPanes } from "./ProjectPanes";
import { useContext } from "solid-js";
import { ToastQueueContext } from "../ink/messageToast";

afterEach(cleanup);

const frame = () => new Promise<void>(resolve => requestAnimationFrame(() => resolve()));

const mountPanes = async (first: string, ...rest: string[]) => {
  const paths = [first, ...rest];
  const connections = new Map<string, ConnectedProject>();
  const fits: string[] = [];

  for (const path of paths) {
    const { connected } = await connectFakeProject([terminal("a")], [info("t-a")], 0, () => null, { name: path.slice(1), path });

    connected.rail.select("a");
    connections.set(path, connected);
  }

  const [known, setKnown] = createSignal(connections, { equals: false });
  const [active, setActive] = createSignal<string | null>(first);

  const Panes = () => {
    const toasts = useContext(ToastQueueContext);

    if (!toasts) throw new Error("ToastHost provides the queue");

    const panes = createProjectPanes({
      active,
      toasts,
      connectionOf: path => known().get(path),
      createEmulator: () => {
        const base = fakeEmulators().factory;

        return (id, copy) => {
          const emulator = base(id, copy);
          const fit = emulator.fit;

          emulator.fit = () => {
            fits.push(document.querySelector(".pane-host:not([data-inactive])")?.getAttribute("data-path") ?? "?");

            return fit();
          };

          return emulator;
        };
      },
      observeTerminal: () => {},
      arrival: () => undefined,
      focusPane: () => {},
      notice: () => null,
      openObject: () => {},
      over: () => null,
      header: () => null,
    });

    return <>{panes.view()}</>;
  };

  render(() => <ToastHost><Panes /></ToastHost>);
  flush();

  const show = (path: string) => { setActive(path); flush(); };

  for (const path of rest) show(path);

  show(first);

  return { show, fits, close: (path: string) => { connections.delete(path); setKnown(connections); flush(); } };
};

const mapRows = () => captureEvery(document.body).filter(row => row.value === "action:chord:⇧⌘G");

it("pm2j_kept_inactive_panes_hold_no_app_or_leader_registration_and_no_centre_view", async () => {
  const panes = await mountPanes("/a", "/b");
  const values = () => captureEvery(document.body).map(row => row.value);

  expect(document.querySelectorAll(".pane-host")).toHaveLength(2);
  expect(document.querySelectorAll(".pane-host[data-inactive]")).toHaveLength(1);
  expect(mapRows()).toHaveLength(1);
  expect(new Set(values()).size).toBe(values().length);
  expect(liveOwnerConflicts()).toEqual([]);
  expect(document.querySelector(".pane-host[data-inactive] .play-marks")).toBeNull();
  panes.show("/b");
  expect(mapRows()).toHaveLength(1);
});

it("pm2j_repeated_switches_leave_no_duplicate_registration", async () => {
  const panes = await mountPanes("/a", "/b");
  const before = captureEvery(document.body).length;

  for (let round = 0; round < 3; round++) {
    panes.show("/b");
    panes.show("/a");
  }

  expect(liveOwnerConflicts()).toEqual([]);
  expect(captureEvery(document.body)).toHaveLength(before);
});

it("pm2j_closing_a_project_leaves_the_pane_terminal_focus_target_in_the_shown_one", async () => {
  const panes = await mountPanes("/a", "/b");

  panes.show("/b");
  panes.show("/a");

  panes.close("/b");
  expect(focusTarget("pane.terminal")?.closest(".pane-host")?.getAttribute("data-path")).toBe("/a");
});

it("pm2m_a_window_resize_fits_only_the_shown_pane", async () => {
  const panes = await mountPanes("/a", "/b", "/c");

  await frame();
  await frame();
  panes.fits.length = 0;
  window.dispatchEvent(new Event("resize"));
  await frame();
  await frame();
  expect(panes.fits).toEqual(["/a"]);
});
