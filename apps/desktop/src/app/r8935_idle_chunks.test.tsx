import { copy } from "../pads/copy";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@solidjs/testing-library";
import { createSignal, flush } from "solid-js";
import { afterEach, expect, it, vi } from "vitest";
import { Tabs } from "../ui/Tabs";
import { DrawerHost } from "../drawer/DrawerHost";
import { ConnectedProjectContext, connectProject } from "../state/connectedProject";
import { createFakeApp } from "../testing/fakeApp";
import { ToastHost } from "../testing/toastHost";
import { agent } from "../testing/nodes";
import { padHandlers, todoHandlers } from "../testing/stores";
import { showEverything, withScopeRow } from "../testing/showEverything";
import { Shelf, createShelfTabs } from "../shelf/Shelf";
import { PadDrawer } from "../pads/PadDrawer";
import { padOf, AGENT } from "../pads/padsFixture";
import { mountRail, rowOf } from "../rail/railFixture";
import { COMPARISON } from "../changes/noteHarness";
import "../changes/ChangesView";
import { chunkImports, loadChunksOnIdle, whenIdle } from "./idleChunks";
import { todo } from "../todos/testHarness";
import { copy as todoCopy } from "../todos/copy";

afterEach(cleanup);

const SURFACES = ["pad.drawer", "pad.list", "todo.list", "changes.reader", "pad.editor"];

const imported = () => Object.fromEntries(Object.entries(chunkImports()).filter(([key]) => SURFACES.includes(key) ));

let goIdle: () => void = () => {};

const afterFirstPaint = async () => {
  loadChunksOnIdle(run => { goIdle = run; });
  expect(imported()).toEqual(Object.fromEntries(SURFACES.map(key => [key, 0])));
  goIdle();
  await waitFor(() => expect(imported()).toEqual(Object.fromEntries(SURFACES.map(key => [key, 1]))));
};

const openEverything = async () => {
  const seen: string[] = [];
  const watch = new MutationObserver(records => { for (const record of records) for (const node of record.addedNodes) if (/loading/i.test((node.textContent ?? "").replace(copy.surfaceLoading(copy.pads), "").replace(todoCopy.loadingTodos, ""))) seen.push(node.textContent ?? ""); });

  watch.observe(document.body, { childList: true, subtree: true });

  const app = createFakeApp();
  app.handlers["rail.tree"] = () => withScopeRow([]);
  Object.assign(app.handlers, padHandlers({ pads: [padOf("plan", AGENT, "# Plan\n\nBody")], history: [] }, () => {}), todoHandlers({ todos: [todo(1, { title: "First" })] }, () => {}));

  const connected = await connectProject(app, { name: "p", path: "/r8935" }, () => true, () => 0);

  await showEverything(connected);

  const [tab, setTab] = createSignal<"todos" | "pads">("todos");

  const Frame = () => {
    const tabs = createShelfTabs({ tab, setTab });

    return <Tabs.RootProvider value={tabs}><Shelf open={() => true} /></Tabs.RootProvider>;
  };

  render(() => <ToastHost><ConnectedProjectContext value={connected}><Frame /><DrawerHost drawer={connected.drawer} reducedMotion={() => true} /></ConnectedProjectContext></ToastHost>);
  await waitFor(() => expect(document.querySelector("[data-todo]")).not.toBeNull());

  setTab("pads");
  flush();
  expect(document.querySelector(".pads-tab")).not.toBeNull();

  connected.drawer.open(() => <ConnectedProjectContext value={connected}><PadDrawer name="plan" pads={() => [padOf("plan", AGENT, "# Plan\n\nBody")]} onLateFailure={() => {}} /></ConnectedProjectContext>, "key");
  await waitFor(() => expect(document.querySelector("[data-walk]")).not.toBeNull());
  cleanup();

  await mountRail([agent("a", "idle", "ready")], [], () => null, () => false, { pane: true }, [], { name: "p", path: "/p" }, rail => {
    rail.handlers["agent.ownedChanges"] = () => ({ groups: [{ repo: "/p", checkout: "/p", branch: "main", base: "main", base_commit: "1111111", files: [{ path: "own.ts", status: "modified", line: 1, counts: { added: 1, removed: 0 }, blob: null }] }] });
    rail.handlers["agent.compareFile"] = ({ path }) => ({ ...COMPARISON, oldPath: path, newPath: path });
  });
  fireEvent.click(await within(rowOf("a")).findByRole("button", { name: "1 changed file" }));
  await screen.findByRole("region", { name: "Changes" });
  watch.disconnect();

  return seen;
};

it("r8935b_pad_todo_and_changes_chunks_load_after_first_paint_on_idle", async () => {
  await afterFirstPaint();
  await openEverything();
  loadChunksOnIdle(run => run());
  expect(imported()).toEqual(Object.fromEntries(SURFACES.map(key => [key, 1])));
});

it("r8935c_the_first_open_of_a_pad_todo_or_changes_shows_no_loading_frame", async () => {
  loadChunksOnIdle(run => run());
  await waitFor(() => expect(imported()).toEqual(Object.fromEntries(SURFACES.map(key => [key, 1]))));
  expect(await openEverything()).toEqual([]);
});

it("r8935b_a_helper_waits_for_the_webview_to_go_idle", () => {
  const waiting: (() => void)[] = [];
  const run = vi.fn();

  vi.stubGlobal("requestIdleCallback", (callback: () => void) => waiting.push(callback));
  whenIdle(run);
  expect(run).not.toHaveBeenCalled();
  waiting.forEach(callback => callback());
  expect(run).toHaveBeenCalledTimes(1);
  vi.unstubAllGlobals();
});
