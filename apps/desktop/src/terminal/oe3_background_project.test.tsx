import { cleanup, render } from "@solidjs/testing-library";
import { createSignal, flush } from "solid-js";
import { afterEach, expect, it, vi } from "vitest";
import { ConnectedProjectContext } from "../state/connectedProject";
import { agent, info, terminal } from "../testing/nodes";
import { ToastHost } from "../testing/toastHost";
import { Pane } from "./Pane";
import { viewedTerminal } from "../testing/viewFrames";
import { connectFakeProject } from "./paneHarness";
import { createViewEmulators } from "./viewPainters";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
  delete window.__ROUNDUP_ONE_ENGINE__;
});

it("oe3_a_pane_of_a_project_in_the_background_shows_no_terminal", async () => {
  window.__ROUNDUP_ONE_ENGINE__ = true;
  vi.stubGlobal("matchMedia", () => ({ matches: false, addEventListener() {}, removeEventListener() {}, addListener() {}, removeListener() {} }));

  const { app, connected } = await connectFakeProject([terminal("a", { terminal_id: "1" })], [info("1")]);
  const [active, setActive] = createSignal(true);
  const createEmulator = createViewEmulators(undefined, () => ({ activate() {}, dispose() {}, onContextLoss() { return { dispose() {} }; } }));
  const open = () => app.outputSubscriptions.filter(({ released }) => !released).length;

  viewedTerminal("1", { cols: 40, rows: 5, lines: ["one"] }).serve(app);
  connected.rail.select("a");
  render(() => <ToastHost><ConnectedProjectContext value={connected}><Pane active={active} createEmulator={createEmulator} /></ConnectedProjectContext></ToastHost>);
  await vi.waitFor(() => expect(open()).toBe(1));
  setActive(false);
  await vi.waitFor(() => expect(open()).toBe(0));
  setActive(true);
  await vi.waitFor(() => expect(open()).toBe(1));
});

it("oe3_a_pane_of_a_project_in_the_background_says_nothing_of_its_agents_output", async () => {
  window.__ROUNDUP_ONE_ENGINE__ = true;
  vi.stubGlobal("matchMedia", () => ({ matches: false, addEventListener() {}, removeEventListener() {}, addListener() {}, removeListener() {} }));

  const { app, connected } = await connectFakeProject([agent("a", "idle", "idle", { terminal_id: "t-a" })], [info("t-a", { owner: "a" })]);
  const [active, setActive] = createSignal(true);
  const createEmulator = createViewEmulators(undefined, () => ({ activate() {}, dispose() {}, onContextLoss() { return { dispose() {} }; } }));

  viewedTerminal("t-a", { cols: 40, rows: 5, lines: ["one"] }).serve(app);
  connected.rail.select("a");
  const { container } = render(() => <ToastHost><ConnectedProjectContext value={connected}><Pane active={active} createEmulator={createEmulator} /></ConnectedProjectContext></ToastHost>);
  const drawn = () => container.querySelectorAll("[data-terminal], .empty-state").length;

  await vi.waitFor(() => expect(drawn()).toBe(1));
  setActive(false);
  flush();
  expect(drawn()).toBe(0);
});
