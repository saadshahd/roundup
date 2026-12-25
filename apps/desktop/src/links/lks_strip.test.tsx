import { cleanup, fireEvent, render, screen, waitFor } from "@solidjs/testing-library";
import { flush } from "solid-js";
import { afterEach, expect, it, vi } from "vitest";
import type { PadRow } from "@contracts/pad/PadRow";
import type { Server } from "@contracts/servers/Server";
import { padReadStorage } from "../pads/padRead";
import { ConnectedProjectContext, connectProject } from "../state/connectedProject";
import { createFakeApp } from "../testing/fakeApp";
import { door, event } from "../testing/nodes";
import { copy } from "./copy";
import { LinkStrip } from "./LinkStrip";

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

const needing = (name: string): PadRow => ({ incarnation: `${name}-1`, name, updated_at: 0, revision: 1, home: "a", creator: { kind: "agent", id: "a", parent: null }, visibility: "shown", need: { kind: "read", why: "read it", by: { kind: "agent", id: "gone", parent: null }, at: 1 } });

const vite: Server = { url: "http://localhost:5173/", name: "vite" };

const unnamed: Server = { url: "http://localhost:3000/", name: null };

const mount = async (setup: { pads?: PadRow[]; servers?: Server[] } = {}) => {
  const app = createFakeApp();
  let shelf = setup.pads ?? [];

  app.handlers["rail.tree"] = () => [door("a", "idle", "waiting")];
  app.handlers["pad.list"] = () => shelf;
  app.handlers["pad.get"] = ({ name }: { name: string }) => shelf.find(pad => pad.name === name) ?? shelf[0] ?? needing(name);
  app.handlers["agent.servers"] = () => ({ servers: setup.servers ?? [] });
  padReadStorage("/p").write({});

  const connected = await connectProject(app, { name: "p", path: "/p" }, () => false, () => 0);

  const view = render(() => <ConnectedProjectContext value={connected}><div class="pane-body"><LinkStrip active={() => true} /></div></ConnectedProjectContext>);
  await connected.rail.settled();
  connected.rail.select("a");
  flush();

  const pane = view.container.querySelector<HTMLElement>(".pane-body") ?? document.body;

  const reshelve = async (next: PadRow[]) => {
    shelf = next;

    for (const name of new Set([...next, ...(setup.pads ?? [])].map(pad => pad.name))) app.emit(event({ name: "pad.changed", data: { name } }));

    await Promise.resolve();
  };

  return { app, connected, pane, reshelve };
};

const serversNow = (app: ReturnType<typeof createFakeApp>, servers: Server[]) => app.emit(event({ name: "agent.servers", data: { id: "a", list: { servers } } }));

const quiet = (pad: PadRow, revision = pad.revision): PadRow => {
  const { need: _need, ...rest } = pad;

  return { ...rest, revision };
};

const labels = () => screen.getAllByRole("button").map(each => each.getAttribute("aria-label"));

it("lks1_the_strip_shows_open_need_pads_then_servers_and_nothing_else", async () => {
  const { connected } = await mount({ pads: [{ ...needing("Old"), need: { kind: "read", why: "x", by: { kind: "agent", id: "gone", parent: null }, at: 1 } }, { ...needing("Plan"), need: { kind: "read", why: "x", by: { kind: "agent", id: "gone", parent: null }, at: 5 } }, { ...needing("Pick"), need: { kind: "pick", why: "choose", by: { kind: "agent", id: "gone", parent: null }, at: 3 } }, quiet(needing("Quiet"))], servers: [vite] });
  const open = vi.spyOn(connected.padCentre, "open");

  await waitFor(() => expect(labels()).toEqual(["Plan", "Pick", "Old", "vite"]));
  expect(screen.getAllByRole("group")).toHaveLength(1);
  fireEvent.click(screen.getByRole("button", { name: "Plan" }));
  expect(open).toHaveBeenCalledTimes(1);
  expect(open.mock.calls[0]?.[0]).toBe("Plan");
});

it("lks1_a_cleared_need_leaves_and_a_new_one_returns", async () => {
  const pad = needing("Plan");
  const { reshelve } = await mount({ pads: [pad] });

  await waitFor(() => expect(labels()).toEqual(["Plan"]));
  await reshelve([quiet(pad, 2)]);
  await waitFor(() => expect(screen.queryByRole("group", { name: copy.region })).toBeNull());
  await reshelve([{ ...pad, revision: 3 }]);
  await waitFor(() => expect(labels()).toEqual(["Plan"]));
});

it("lks1_with_nothing_to_show_no_element_renders_and_the_terminal_box_is_equal", async () => {
  const { app, pane } = await mount();
  const before = pane.children.length;

  await waitFor(() => expect(app.calls.some(call => call.method === "agent.servers")).toBe(true));
  expect(screen.queryByRole("group", { name: copy.region })).toBeNull();
  expect(pane.querySelector(".link-strip")).toBeNull();
  serversNow(app, [vite]);
  await screen.findByRole("group", { name: copy.region });
  expect(pane.children).toHaveLength(before + 1);
  serversNow(app, []);
  await waitFor(() => expect(pane.querySelector(".link-strip")).toBeNull());
  expect(pane.children).toHaveLength(before);
});

it("lks1_a_server_click_opens_its_address_once", async () => {
  const { app } = await mount({ servers: [vite] });

  fireEvent.click(await screen.findByRole("button", { name: "vite" }));
  expect(app.openedTargets).toEqual([{ kind: "url", url: "http://localhost:5173/" }]);
});

it("lks4_an_ended_link_stays_disabled_while_the_pointer_is_on_the_strip", async () => {
  const { app } = await mount({ servers: [vite, unnamed] });
  const strip = await screen.findByRole("group", { name: copy.region });

  fireEvent(strip, new Event("pointerenter"));
  serversNow(app, [unnamed]);
  await waitFor(() => expect(screen.getByRole("button", { name: "vite" }).getAttribute("aria-disabled")).toBe("true"));
  expect(labels()).toEqual(["vite", ":3000"]);
  fireEvent.click(screen.getByRole("button", { name: "vite" }));
  expect(app.openedTargets).toEqual([]);
  fireEvent(strip, new Event("pointerleave"));
  await waitFor(() => expect(labels()).toEqual([":3000"]));
});

it("lks4_an_ended_link_stays_while_focus_is_within_and_leaves_when_both_go", async () => {
  const { app } = await mount({ servers: [vite, unnamed] });
  const strip = await screen.findByRole("group", { name: copy.region });
  const real = HTMLElement.prototype.matches;
  vi.spyOn(HTMLElement.prototype, "matches").mockImplementation(function (this: HTMLElement, selector: string) { return selector === ":focus-visible" || real.call(this, selector); });

  fireEvent.focusIn(screen.getByRole("button", { name: "vite" }));
  serversNow(app, [unnamed]);
  await waitFor(() => expect(screen.getByRole("button", { name: "vite" }).getAttribute("aria-disabled")).toBe("true"));
  fireEvent(strip, new Event("pointerenter"));
  fireEvent.focusOut(screen.getByRole("button", { name: "vite" }));
  expect(labels()).toEqual(["vite", ":3000"]);
  fireEvent(strip, new Event("pointerleave"));
  await waitFor(() => expect(labels()).toEqual([":3000"]));
});

it("lks4_a_new_link_joins_at_the_left_without_moving_the_others", async () => {
  const { app } = await mount({ servers: [vite] });
  const strip = await screen.findByRole("group", { name: copy.region });

  fireEvent(strip, new Event("pointerenter"));
  serversNow(app, [vite, unnamed]);
  await waitFor(() => expect(labels()).toEqual([":3000", "vite"]));
});

const resize = (pane: HTMLElement, width: number) => {
  Object.defineProperty(pane, "clientWidth", { configurable: true, value: width });

  for (const each of observers) each.callback([], each);
};

const observers: ResizeObserver[] & { callback: ResizeObserverCallback }[] = [];

const stubObserver = () => vi.stubGlobal("ResizeObserver", class {
  constructor(public callback: ResizeObserverCallback) { observers.push(this); }
  observe() {}
  unobserve() {}
  disconnect() {}
});

it("lks5_names_show_for_every_link_or_for_none", async () => {
  stubObserver();

  try {
    const { app, pane } = await mount({ servers: [vite, unnamed] });

    await screen.findByRole("group", { name: copy.region });
    await Promise.resolve();
    resize(pane, 600);
    await waitFor(() => expect(pane.querySelectorAll(".strip-name")).toHaveLength(2));
    resize(pane, 300);
    await waitFor(() => expect(pane.querySelectorAll(".strip-name")).toHaveLength(0));
    serversNow(app, [vite]);
    await waitFor(() => expect(labels()).toEqual(["vite"]));
    await waitFor(() => expect(pane.querySelectorAll(".strip-name")).toHaveLength(1));
  } finally {
    vi.unstubAllGlobals();
    observers.length = 0;
  }
});

it("lks5_every_link_keeps_its_full_accessible_name", async () => {
  stubObserver();

  try {
    const { pane } = await mount({ pads: [needing("Plan")], servers: [vite, unnamed] });

    await waitFor(() => expect(labels()).toEqual(["Plan", "vite", ":3000"]));
    resize(pane, 900);
    await waitFor(() => expect(pane.querySelectorAll(".strip-name")).toHaveLength(3));
    expect(labels()).toEqual(["Plan", "vite", ":3000"]);
    resize(pane, 300);
    await waitFor(() => expect(pane.querySelectorAll(".strip-name")).toHaveLength(0));
    expect(labels()).toEqual(["Plan", "vite", ":3000"]);
  } finally {
    vi.unstubAllGlobals();
    observers.length = 0;
  }
});
