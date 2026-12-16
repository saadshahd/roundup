import { cleanup, fireEvent, render, screen, waitFor } from "@solidjs/testing-library";
import { afterEach, expect, it, vi } from "vitest";
import type { ConnectedProject } from "../state/connectedProject";
import { closeBoard, pullBoard } from "../boards/open";
import { RequestedApp as App } from "../testing/requestedApp";
import { seedApp } from "../testing/seeds";

afterEach(() => { cleanup(); localStorage.clear(); vi.restoreAllMocks(); connected = null; live.clear(); });

let connected: ConnectedProject | null = null;

let observers = 0;

let timers = 0;

const live = new Set<unknown>();

const track = () => {
  const Real = globalThis.ResizeObserver;

  globalThis.ResizeObserver = class extends Real {
    observe(target: Element, options?: ResizeObserverOptions) { live.add(this); super.observe(target, options); }
    disconnect() { live.delete(this); super.disconnect(); }
  };
  const pending = new Set<unknown>();
  const set = globalThis.setInterval;
  const clear = globalThis.clearInterval;

  vi.spyOn(globalThis, "setInterval").mockImplementation((handler, timeout) => {
    const id = set(handler, timeout);

    if (new Error().stack?.split("\n")[2]?.includes("/apps/desktop/src/")) pending.add(id);

    return id;
  });
  vi.spyOn(globalThis, "clearInterval").mockImplementation(id => { pending.delete(id); clear(id); });

  return () => { observers = live.size; timers = pending.size; };
};

const open = async () => {
  render(() => <App app={seedApp("agents-10", Date.now()).app} initialShelfOpen={false} reducedMotion={() => true} clock={Date.now} prepareIdle={each => { connected = each; }} />);
  await screen.findAllByRole("treeitem");
};

const settings = () => fireEvent.keyDown(window, { key: ",", code: "Comma", metaKey: true });

it("u9870g_a_closed_surface_keeps_no_interior_mounted", async () => {
  await open();
  expect(document.querySelector("[data-surface=settings]")).toBeNull();
  expect(document.querySelector(".settings-view")).toBeNull();
  expect(document.querySelector(".pad-centre")?.childElementCount ?? 0).toBe(0);
  expect(document.querySelector(".board-centre")?.childElementCount ?? 0).toBe(0);
  expect(document.querySelectorAll(".drawer > :not(.drawer-controls)")).toHaveLength(0);
  settings();
  await screen.findByRole("region", { name: "Settings" });
  settings();
  fireEvent.keyDown(screen.getByRole("region", { name: "Settings" }), { key: "Escape" });
  await waitFor(() => expect(document.querySelector(".settings-view")).toBeNull());
});

it("u9870h_a_covered_centre_view_renders_nothing", async () => {
  await open();
  fireEvent.keyDown(window, { key: "g", code: "KeyG", metaKey: true, shiftKey: true });
  await waitFor(() => expect(document.querySelector(".map-level, .map-crumbs")).not.toBeNull());
  settings();
  await screen.findByRole("region", { name: "Settings" });
  expect(document.querySelector(".map-level, .map-crumbs")).toBeNull();
  expect(document.querySelector(".pane-screen")).not.toBeNull();
});

const interior = (selector: string) => document.querySelectorAll(`${selector} > :not(.drawer-controls) *, ${selector} > :not(.drawer-controls)`).length;

const surfaces = {
  pad: { selector: ".pad-centre", open: () => connected?.padCentre.open("notes"), close: () => connected?.padCentre.close() },
  board: { selector: ".board-centre", open: () => pullBoard({ projectPath: connected?.project.path ?? "", home: "home", workstream: "sketch" }), close: () => closeBoard() },
  drawer: { selector: ".drawer", open: () => connected?.drawer.open(() => <p>item</p>, "key", { kind: "todo", project: connected?.project.path ?? "" }), close: () => connected?.drawer.close("key") },
};

it.each(Object.entries(surfaces))("u9870i_pad_board_and_drawer_keep_nothing_after_open_close_%s", async (_name, surface) => {
  const read = track();

  await open();
  await new Promise(done => setTimeout(done, 300));
  const before = { nodes: interior(surface.selector), observers: (read(), observers), timers };

  surface.open();
  await waitFor(() => expect(document.querySelector(`${surface.selector}[data-open="true"]`)).not.toBeNull());
  surface.close();
  await waitFor(() => {
    read();
    expect({ nodes: interior(surface.selector), observers, timers }).toEqual({ nodes: before.nodes, observers: before.observers, timers: before.timers });
  });
  expect(document.querySelectorAll(`${surface.selector} [style*="visibility: hidden"], ${surface.selector} [style*="opacity: 0"]`)).toHaveLength(0);
});

it("u9870j_a_covered_changes_view_holds_nothing", async () => {
  const read = track();

  await open();
  const agent = connected?.rail.nodes.find(node => node.kind === "agent");

  connected?.rail.select(agent?.id ?? null);
  connected?.showView("changes");
  await waitFor(() => expect(document.querySelector("[data-changes-view], .changes-view")).not.toBeNull());
  const view = () => document.querySelector("[data-changes-view], .changes-view");
  const host = view()?.parentElement ?? document.body;
  const before = (read(), observers);
  let updates = 0;
  
  settings();
  await screen.findByRole("region", { name: "Settings" });
  await waitFor(() => expect(view()).toBeNull());
  const watch = new MutationObserver(records => { updates += records.length; });

  watch.observe(host, { subtree: true, childList: true, attributes: true, characterData: true });
  await new Promise(done => setTimeout(done, 50));
  watch.disconnect();
  read();
  expect(observers).toBeLessThanOrEqual(before);
  expect(host.querySelectorAll(".changes-view, [data-changes-view]")).toHaveLength(0);
  expect(updates).toBe(0);
  fireEvent.keyDown(screen.getByRole("region", { name: "Settings" }), { key: "Escape" });
  await waitFor(() => expect(view()).not.toBeNull());
});

it("u9870k_a_rail_move_updates_only_the_activated_surface", async () => {
  await open();
  const rows = screen.getAllByRole("treeitem");
  const second = rows[1] ?? document.body;
  const counts = new Map<string, number>();
  const watchers: MutationObserver[] = [];

  const watch = (name: string, selector: string) => {
    const target = document.querySelector(selector);

    if (!target) return;
    const each = new MutationObserver(records => counts.set(name, (counts.get(name) ?? 0) + records.length));

    each.observe(target, { subtree: true, childList: true, characterData: true });
    watchers.push(each);
  };

  watch("pad", ".pad-centre");
  watch("board", ".board-centre");
  watch("changes", ".changes-view, [data-changes-view]");
  watch("map", ".map-level");
  fireEvent.click(second);
  await screen.findAllByRole("treeitem");
  await new Promise(done => setTimeout(done, 50));
  fireEvent.keyDown(second, { key: "ArrowDown" });
  await new Promise(done => setTimeout(done, 50));
  watchers.forEach(each => each.disconnect());
  expect(Object.fromEntries(counts)).toEqual({});
});
