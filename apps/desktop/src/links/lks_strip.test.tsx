import { cleanup, fireEvent, render, screen, waitFor } from "@solidjs/testing-library";
import { flush } from "solid-js";
import { afterEach, expect, it, vi } from "vitest";
import type { RailNode } from "@contracts/agent/RailNode";
import type { LiveServer } from "@contracts/links/LiveServer";
import type { Pad } from "@contracts/pad/Pad";
import { padReadStorage } from "../pads/padRead";
import { ConnectedProjectContext, connectProject } from "../state/connectedProject";
import { createFakeApp } from "../testing/fakeApp";
import { door, event } from "../testing/nodes";
import { LinkStrip } from "./LinkStrip";

afterEach(() => { cleanup(); vi.unstubAllGlobals(); vi.restoreAllMocks(); });

const needing = (name: string, at: number, home: string | null = "a", kind: "read" | "pick" = "read"): Pad => ({
  incarnation: `${name}-1`, name, text: "x", updated_at: 0, revision: 1, home, creator: { kind: "agent", id: "a", parent: null }, visibility: "shown",
  need: { kind, why: "why", by: { kind: "agent", id: "gone", parent: null }, at },
});

const quiet = (name: string): Pad => {
  const { need: _need, ...rest } = needing(name, 0);

  return rest;
};

const server = (port: number, name: string | null = null): LiveServer => ({ url: `http://localhost:${port}/`, name });

const mount = async (setup: { pads?: Pad[]; servers?: LiveServer[]; nodes?: RailNode[] } = {}) => {
  const app = createFakeApp();

  app.handlers["rail.tree"] = () => setup.nodes ?? [door("a", "idle", "waiting")];
  app.handlers["pad.list"] = () => setup.pads ?? [];
  app.handlers["agent.servers"] = () => setup.servers ?? [];
  padReadStorage("/p").write({});

  const connected = await connectProject(app, { name: "p", path: "/p" }, () => false, () => 0);

  render(() => <ConnectedProjectContext value={connected}><div class="pane-body"><div class="pane-screen" /><LinkStrip active={() => true} /></div></ConnectedProjectContext>);
  await connected.rail.settled();
  connected.rail.select("a");
  flush();

  return { app, connected };
};

const strip = () => document.querySelector(".link-strip");

const link = (at: number) => [...document.querySelectorAll<HTMLElement>(".link-strip .strip-link")].at(at) ?? document.body;

const names = () => [...document.querySelectorAll(".link-strip .strip-link")].map(each => each.getAttribute("aria-label"));

const shown = () => [...document.querySelectorAll(".link-strip .strip-link")].map(each => each.textContent);

const serversNow = (app: ReturnType<typeof createFakeApp>, servers: LiveServer[]) => app.emit(event({ name: "agent.servers", data: { id: "a", servers } }));

it("lks1_with_no_need_and_no_server_nothing_is_drawn_and_the_terminal_is_unchanged", async () => {
  await mount({ pads: [needing("Elsewhere", 1, "other"), quiet("Quiet")] });
  const terminal = document.querySelector<HTMLElement>(".pane-screen");
  const before = document.querySelector(".pane-body")?.outerHTML;

  await new Promise(resolve => setTimeout(resolve, 0));
  flush();
  expect(strip()).toBeNull();
  expect(terminal?.contains(document.querySelector(".link-strip"))).toBe(false);
  expect(document.querySelector(".pane-body")?.outerHTML).toBe(before);
});

it("lks1_pads_come_first_newest_need_first_then_servers_and_a_click_opens_each_once", async () => {
  const { app, connected } = await mount({ pads: [needing("Old", 1), needing("New", 5, "a", "pick")], servers: [server(5312, "Draft")] });
  const open = vi.spyOn(connected.padCentre, "open").mockImplementation(() => undefined);

  await waitFor(() => expect(names()).toEqual(["New", "Old", "Draft"]));

  fireEvent.click(screen.getByRole("button", { name: "New" }));
  expect(open).toHaveBeenCalledTimes(1);
  expect(open.mock.calls[0]?.[0]).toBe("New");
  expect(app.openedTargets).toEqual([]);

  fireEvent.click(screen.getByRole("button", { name: "Draft" }));
  await waitFor(() => expect(app.openedTargets).toEqual([{ kind: "url", url: "http://localhost:5312/" }]));
  expect(open).toHaveBeenCalledTimes(1);
});

it("lks1_a_server_event_adds_and_removes_links_and_an_unnamed_server_is_named_by_its_port", async () => {
  const { app } = await mount();

  expect(strip()).toBeNull();
  serversNow(app, [server(3000)]);
  await waitFor(() => expect(names()).toEqual([":3000"]));
  serversNow(app, []);
  await waitFor(() => expect(strip()).toBeNull());
});

it("lks4_pointer_on_the_strip_keeps_an_ended_link_disabled_and_a_new_one_joins_at_the_left", async () => {
  const { app } = await mount({ servers: [server(3000, "Old")] });

  await waitFor(() => expect(names()).toEqual(["Old"]));
  fireEvent.pointerEnter(strip() ?? document.body);

  serversNow(app, [server(4000, "New")]);
  await waitFor(() => expect(names()).toEqual(["New", "Old"]));

  const ended = link(1);

  expect(ended.getAttribute("aria-disabled")).toBe("true");
  expect(link(0).getAttribute("aria-disabled")).toBeNull();
  fireEvent.click(ended);
  expect(app.openedTargets).toEqual([]);

  fireEvent.pointerLeave(strip() ?? document.body);
  await waitFor(() => expect(names()).toEqual(["New"]));
});

it("lks4_keyboard_focus_on_the_strip_holds_the_row_until_focus_leaves", async () => {
  const { app } = await mount({ servers: [server(3000, "Old")] });

  await waitFor(() => expect(names()).toEqual(["Old"]));
  const kept = link(0);

  vi.spyOn(kept, "matches").mockReturnValue(true);
  fireEvent.focusIn(kept);
  serversNow(app, []);
  await waitFor(() => expect(kept.getAttribute("aria-disabled")).toBe("true"));
  expect(kept.isConnected).toBe(true);
  fireEvent.click(kept);
  expect(app.openedTargets).toEqual([]);
  fireEvent.focusOut(kept);
  await waitFor(() => expect(strip()).toBeNull());
});

const withPaneWidth = async (width: number, servers: LiveServer[]) => {
  const callbacks: (() => void)[] = [];

  vi.stubGlobal("ResizeObserver", class { constructor(run: () => void) { callbacks.push(run); } observe() {} disconnect() {} });
  vi.spyOn(Element.prototype, "clientWidth", "get").mockImplementation(() => width);
  await mount({ servers });
  await waitFor(() => expect(strip()).not.toBeNull());
  callbacks.forEach(run => run());
  flush();
};

it("lks5_with_room_every_link_shows_its_name_and_in_a_narrow_pane_none_does", async () => {
  const servers = [server(3000, "First server"), server(4000, "Second server")];

  await withPaneWidth(800, servers);
  await waitFor(() => expect(names()).toEqual(["First server", "Second server"]));
  expect(shown()).toEqual(names());
  cleanup();

  await withPaneWidth(150, servers);
  await waitFor(() => expect(names()).toEqual(["First server", "Second server"]));
  expect(shown()).toEqual(["", ""]);
});
