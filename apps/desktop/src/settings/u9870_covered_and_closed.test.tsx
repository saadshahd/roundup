import { cleanup, fireEvent, render, screen, waitFor } from "@solidjs/testing-library";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import type { ConnectedProject } from "../state/connectedProject";
import { installFakeExcalidraw, uninstallFakeExcalidraw } from "../boards/boardsFixture";
import { closeBoard, pullBoard } from "../boards/open";
import { RequestedApp as App } from "../testing/requestedApp";
import { seedApp } from "../testing/seeds";

beforeEach(() => { installFakeExcalidraw(); });

afterEach(() => { uninstallFakeExcalidraw(); cleanup(); localStorage.clear(); vi.restoreAllMocks(); connected = null; live.clear(); });

let connected: ConnectedProject | null = null;

let observers = 0;

let timers = 0;

const live = new Map<unknown, Set<Element>>();

const track = () => {
  const Real = globalThis.ResizeObserver;

  globalThis.ResizeObserver = class extends Real {
    observe(target: Element, options?: ResizeObserverOptions) { live.set(this, (live.get(this) ?? new Set()).add(target)); super.observe(target, options); }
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
  board: { selector: ".board-centre", open: () => pullBoard({ projectPath: connected?.project.path ?? "", home: "home", workstream: "sketch", railItem: connected?.rail.selected() ?? null }), close: () => closeBoard() },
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
  track();

  await open();
  const agent = connected?.rail.nodes.find(node => node.kind === "agent");

  connected?.rail.select(agent?.id ?? null);
  connected?.showView("changes");
  await waitFor(() => expect(document.querySelector("[data-changes-view], .changes-view")).not.toBeNull());
  const view = () => document.querySelector("[data-changes-view], .changes-view");
  const host = view()?.parentElement ?? document.body;
  let updates = 0;

  settings();
  await screen.findByRole("region", { name: "Settings" });
  await waitFor(() => expect(view()).toBeNull());
  const watch = new MutationObserver(records => { updates += records.length; });

  watch.observe(host, { subtree: true, childList: true, attributes: true, characterData: true });
  await new Promise(done => setTimeout(done, 50));
  watch.disconnect();
  expect([...live.values()].flatMap(targets => [...targets]).filter(target => target.closest(".changes-view"))).toHaveLength(0);
  expect(host.querySelectorAll(".changes-view, [data-changes-view]")).toHaveLength(0);
  expect(updates).toBe(0);
  fireEvent.keyDown(screen.getByRole("region", { name: "Settings" }), { key: "Escape" });
  await waitFor(() => expect(view()).not.toBeNull());
});

const sections = { pad: ".pad-centre", board: ".board-centre", changes: ".changes-view", pane: ".pane-body, .pane-screen, .project-center-content, .hint-line, .link-strip", map: ".map-level, .map-crumbs" };

const others = (counts: Record<string, number>, own: string) => Object.keys(counts).filter(name => name !== own && name !== "pane");

const measure = async (move: () => void) => {
  const counts: Record<string, number> = {};

  const watch = new MutationObserver(records => {
    for (const record of records) {
      const target = record.target instanceof Element ? record.target : record.target.parentElement;
      const added = [...record.addedNodes].filter((node): node is Element => node instanceof Element);

      for (const [name, selector] of Object.entries(sections)) if (target?.closest(selector) || added.some(node => node.matches(selector) || node.querySelector(selector))) counts[name] = (counts[name] ?? 0) + 1;
    }
  });

  watch.observe(document.body, { subtree: true, childList: true, characterData: true });
  move();
  await new Promise(done => setTimeout(done, 400));
  watch.disconnect();

  return counts;
};

const reach = {
  map: () => fireEvent.keyDown(window, { key: "g", code: "KeyG", metaKey: true, shiftKey: true }),
  changes: () => { connected?.rail.select(connected.rail.nodes.find(node => node.kind === "agent")?.id ?? null); connected?.showView("changes"); },
  pad: () => connected?.padCentre.open("notes"),
  board: () => pullBoard({ projectPath: connected?.project.path ?? "", home: "home", workstream: "sketch", railItem: connected?.rail.selected() ?? null }),
};

const moves = {
  click: (row: HTMLElement | undefined) => { const at = row ?? document.body; fireEvent.pointerDown(at); fireEvent.mouseDown(at); fireEvent.pointerUp(at); fireEvent.click(at); },
  arrow: (row: HTMLElement | undefined) => { row?.focus(); fireEvent.keyDown(document.activeElement ?? document.body, { key: "ArrowDown" }); fireEvent.keyDown(document.activeElement ?? document.body, { key: "Enter" }); },
};

it.each(["map", "pad", "board"] as const)("u9870k_a_rail_move_updates_only_the_activated_surface_%s", async kind => {
  await open();
  const rows = () => [...document.querySelectorAll<HTMLElement>(".rail-row[data-id]")];

  const arrived = await measure(reach[kind]);

  expect(arrived[kind]).toBeGreaterThan(0);
  expect(others(arrived, kind)).toEqual([]);

  for (const move of [moves.click, moves.arrow]) {
    await measure(reach[kind]);
    await new Promise(done => setTimeout(done, 300));
    const target = rows().find(row => row.dataset.id !== connected?.rail.selected());
    const moved = await measure(() => move(target));

    expect(moved.pane).toBeGreaterThan(0);
    expect(others(moved, "pane").filter(name => name !== kind)).toEqual([]);
  }
});

it.each(["click", "arrow"] as const)("u9870l_a_left_surface_stops_updating_%s", async how => {
  const app = seedApp("agents-10", Date.now()).app;
  const file = (path: string) => ({ path, status: "modified" as const, line: 1, counts: null, blob: null });
  let files = [file("a.ts")];

  app.handlers["agent.ownedChanges"] = () => ({ groups: [{ repo: "/p/work", checkout: "/p/work", branch: "work", base: "main", base_commit: "1111111", files }] });
  render(() => <App app={app} initialShelfOpen={false} reducedMotion={() => true} clock={Date.now} prepareIdle={each => { connected = each; }} />);
  await screen.findAllByRole("treeitem");
  const agent = connected?.rail.nodes.find(node => node.kind === "agent");

  connected?.rail.select(agent?.id ?? null);
  connected?.showView("changes");
  await waitFor(() => expect(document.querySelector(".changes-view")).not.toBeNull());
  const target = [...document.querySelectorAll<HTMLElement>(".rail-row[data-id]")].find(row => row.dataset.id !== agent?.id);
  const moved = await measure(() => moves[how](target));

  expect(moved.pane).toBeGreaterThan(0);
  expect(connected?.rail.selected()).not.toBe(agent?.id);
  expect(document.querySelector(".changes-view")).toBeNull();
  const pushed = await measure(() => { files = [file("a.ts"), file("b.ts")]; void connected?.owned.refresh(agent?.id ?? ""); });

  expect(pushed.changes ?? 0).toBe(0);
});
