import * as xtermModule from "@xterm/xterm";
import { cleanup, render } from "@solidjs/testing-library";
import { createSignal, flush, useContext } from "solid-js";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { ToastQueueContext } from "../ink/messageToast";
import { door, info } from "../testing/nodes";
import { ToastHost } from "../testing/toastHost";
import { viewedTerminal } from "../testing/viewFrames";
import { connectFakeProject } from "./paneHarness";
import { createProjectPanes } from "./ProjectPanes";

beforeEach(() => {
  window.__ROUNDUP_ONE_ENGINE__ = true;
  vi.stubGlobal("matchMedia", () => ({ matches: false, addEventListener() {}, removeEventListener() {}, addListener() {}, removeListener() {} }));
});

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
  delete window.__ROUNDUP_ONE_ENGINE__;
});

const openProject = async (path: string) => {
  const { app, connected } = await connectFakeProject([door("d", "idle", "idle")], [info("t-d", { owner: "d" })], 0, () => null, { name: path.slice(1), path });

  viewedTerminal("t-d", { cols: 40, rows: 5, lines: [`${path} row`] }).serve(app);
  connected.rail.select("d");

  return { app, connected };
};

it("oe3_projects_hand_one_painter_to_each_other", async () => {
  const made = vi.spyOn(xtermModule, "Terminal");
  const projects = new Map([["/A", await openProject("/A")], ["/B", await openProject("/B")]]);
  const [active, setActive] = createSignal<string | null>("/A");

  const Panes = () => {
    const toasts = useContext(ToastQueueContext);

    if (!toasts) throw new Error("expected ToastQueueContext");

    return <>{createProjectPanes({
      active,
      toasts,
      connectionOf: path => projects.get(path)?.connected,
      createEmulator: () => undefined,
      observeTerminal: () => {},
      arrival: () => undefined,
      focusPane: () => {},
      notice: () => null,
      openObject: () => {},
      over: () => null,
      header: () => null,
    }).view()}</>;
  };

  const { container } = render(() => <ToastHost><Panes /></ToastHost>);
  const drawnIn = () => [...container.querySelectorAll("[data-terminal]")].map(element => element.closest<HTMLElement>(".pane-host")?.dataset.path);
  const streaming = () => [...projects].flatMap(([path, { app }]) => app.outputSubscriptions.some(({ released }) => !released) ? [path] : []);

  await vi.waitFor(() => expect(drawnIn()).toEqual(["/A"]));

  for (const path of ["/B", "/A", "/B"]) {
    setActive(path);
    flush();
    expect(drawnIn()).toEqual([path]);
    await vi.waitFor(() => expect(streaming()).toEqual([path]));
    expect(made).toHaveBeenCalledOnce();
  }

  const typedInto = () => [...projects.values()].map(({ app }) => app.calls.flatMap(({ method, params }) => method === "terminal.write" ? [params] : []));

  container.querySelector<HTMLTextAreaElement>(".xterm-helper-textarea")?.focus();
  document.activeElement?.dispatchEvent(new InputEvent("input", { data: "k", inputType: "insertText", bubbles: true }));
  await vi.waitFor(() => expect(typedInto()).toEqual([[], [{ id: "t-d", data: btoa("k") }]]));
});
