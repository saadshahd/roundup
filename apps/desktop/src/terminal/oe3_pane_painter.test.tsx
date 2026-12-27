import * as xtermModule from "@xterm/xterm";
import { cleanup, render } from "@solidjs/testing-library";
import { flush } from "solid-js";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { ConnectedProjectContext } from "../state/connectedProject";
import { door, info } from "../testing/nodes";
import { ToastHost } from "../testing/toastHost";
import { viewedTerminal } from "../testing/viewFrames";
import { lazyEmulators } from "./lazyEmulator";
import { Pane } from "./Pane";
import { connectFakeProject } from "./paneHarness";
import { createViewEmulators } from "./viewPainters";

const unfollowed = vi.fn();

beforeEach(() => {
  unfollowed.mockClear();
  vi.stubGlobal("matchMedia", () => ({ matches: false, addEventListener() {}, removeEventListener: unfollowed, addListener() {}, removeListener() {} }));
});

afterEach(() => {
  cleanup();
  vi.useRealTimers();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

const mountPane = async () => {
  const made = vi.spyOn(xtermModule, "Terminal");
  const { app, connected } = await connectFakeProject(["a", "b"].map(id => door(id, "idle", "idle")), ["a", "b"].map(id => info(`t-${id}`, { owner: id })));

  for (const id of ["a", "b"]) viewedTerminal(`t-${id}`, { cols: 40, rows: 5, lines: [`${id} row`] }).serve(app);

  const createEmulator = lazyEmulators(async () => createViewEmulators(undefined, () => ({ activate() {}, dispose() {}, onContextLoss() { return { dispose() {} }; } })), true);
  const { container } = render(() => <ToastHost><ConnectedProjectContext value={connected}><Pane createEmulator={createEmulator} /></ConnectedProjectContext></ToastHost>);
  const shown = () => [...container.querySelectorAll<HTMLElement>(".pane-screen [data-terminal]")].map(element => element.dataset.terminal);

  const show = (id: string | null) => {
    connected.rail.select(id);
    flush();
  };

  show("a");
  await vi.waitFor(() => expect(shown()).toEqual(["t-a"]));

  return { made, shown, show };
};

it("oe3_a_pane_hands_its_one_painter_to_the_terminal_it_shows_next", async () => {
  const { made, shown, show } = await mountPane();

  for (const id of ["b", "a", "b"]) {
    show(id);
    expect(shown()).toEqual([`t-${id}`]);
  }

  expect(made).toHaveBeenCalledOnce();
});

it("oe3_a_pane_that_let_its_painter_go_builds_one_for_the_next_terminal", async () => {
  const { made, shown, show } = await mountPane();
  const dropped = vi.spyOn(xtermModule.Terminal.prototype, "dispose");

  expect(unfollowed).not.toHaveBeenCalled();
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
  show(null);
  vi.advanceTimersByTime(2000);
  expect(dropped).toHaveBeenCalledOnce();
  expect(unfollowed).toHaveBeenCalledOnce();

  show("b");
  expect(shown()).toEqual(["t-b"]);
  expect(made).toHaveBeenCalledTimes(2);
});
