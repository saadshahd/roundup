import * as xtermModule from "@xterm/xterm";
import { createRoot } from "solid-js";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { createSwitchProbe } from "../perf/switch";
import { info, node } from "../testing/nodes";
import { present, viewedTerminal } from "../testing/viewFrames";
import { SHOWN_FRAME } from "./lazyEmulator";
import { connectFakeProject } from "./paneHarness";
import { createScreens, type Screens } from "./screens";
import { createViewEmulators } from "./viewPainters";

let screens: Screens | undefined;

beforeEach(() => {
  vi.stubGlobal("matchMedia", () => ({ matches: false, addEventListener() {}, removeEventListener() {}, addListener() {}, removeListener() {} }));
});

afterEach(() => {
  screens?.dispose();
  document.body.replaceChildren();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

it("oe12_a_switch_ends_at_the_first_frame_of_an_agent_that_prints_nothing_and_not_before", async () => {
  const made = vi.spyOn(xtermModule, "Terminal");
  const { app, connected } = await connectFakeProject([node("a"), node("b")], [info("t-a"), info("t-b")]);
  const host = document.body.appendChild(document.createElement("div"));
  const row = document.body.appendChild(document.createElement("div"));

  host.className = "pane-screen";
  row.setAttribute("role", "treeitem");
  row.setAttribute("aria-selected", "true");

  const probe = createSwitchProbe(() => 0, document, undefined, undefined, SHOWN_FRAME);

  screens = createRoot(() => createScreens(connected, createViewEmulators(undefined, () => ({ activate() {}, dispose() {}, onContextLoss() { return { dispose() {} }; } }))));

  for (const id of ["a", "b"]) {
    const terminal = `t-${id}`;
    const print = viewedTerminal(terminal, { cols: 40, rows: 5, lines: [] }).serve(app);

    app.views.delete(terminal);
    row.dataset.id = id;

    if (id === "b") screens.hide("t-a");

    screens.show(terminal, host);
    present(made.mock.instances[0]).refresh(0, 4);
    await new Promise((resolve) => setTimeout(resolve, 60));
    expect(probe.shown(id)).toBe(false);
    print();
    await vi.waitFor(() => expect(probe.shown(id)).toBe(true));
  }
});
