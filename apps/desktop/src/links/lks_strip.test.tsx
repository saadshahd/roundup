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

it("lks1_with_nothing_to_show_no_element_renders_and_the_terminal_box_is_equal", async () => {
  const { app } = await mount({ pads: [needing("Elsewhere", 1, "other"), quiet("Quiet")] });
  const terminal = document.querySelector<HTMLElement>(".pane-screen");
  const before = document.querySelector(".pane-body")?.outerHTML;

  await new Promise(resolve => setTimeout(resolve, 0));
  flush();
  expect(strip()).toBeNull();
  expect(terminal?.contains(document.querySelector(".link-strip"))).toBe(false);
  expect(document.querySelector(".pane-body")?.outerHTML).toBe(before);

  serversNow(app, [server(3000)]);
  await waitFor(() => expect(names()).toEqual([":3000"]));
  serversNow(app, []);
  await waitFor(() => expect(strip()).toBeNull());
  expect(document.querySelector(".pane-body")?.outerHTML).toBe(before);
});

it("lks1_the_strip_shows_open_need_pads_then_servers_and_nothing_else", async () => {
  const { app, connected } = await mount({ pads: [needing("Old", 1), needing("New", 5, "a", "pick"), needing("Elsewhere", 9, "other"), quiet("Quiet")], servers: [server(5312, "Draft")] });
  const open = vi.spyOn(connected.padCentre, "open").mockImplementation(() => undefined);

  await waitFor(() => expect(names()).toEqual(["New", "Old", "Draft"]));
  expect(screen.getByRole("group", { name: "Links" })).toBeTruthy();

  fireEvent.click(screen.getByRole("button", { name: "New" }));
  expect(open).toHaveBeenCalledTimes(1);
  expect(open.mock.calls[0]?.[0]).toBe("New");
  expect(app.openedTargets).toEqual([]);

  fireEvent.click(screen.getByRole("button", { name: "Draft" }));
  await waitFor(() => expect(app.openedTargets).toEqual([{ kind: "url", url: "http://localhost:5312/" }]));
  expect(open).toHaveBeenCalledTimes(1);
});

it("lks1_a_cleared_need_leaves_and_a_new_one_returns", async () => {
  const { app, app: { handlers } } = await mount({ pads: [needing("Draft", 1)] });

  await waitFor(() => expect(names()).toEqual(["Draft"]));
  handlers["pad.get"] = () => quiet("Draft");
  app.emit(event({ name: "pad.changed", data: { name: "Draft" } }));
  await waitFor(() => expect(strip()).toBeNull());

  handlers["pad.get"] = () => needing("Draft", 2);
  app.emit(event({ name: "pad.changed", data: { name: "Draft" } }));
  await waitFor(() => expect(names()).toEqual(["Draft"]));
});

const tipOf = async (target: HTMLElement) => {
  fireEvent.focus(target);
  fireEvent.pointerEnter(target);

  return (await screen.findByRole("tooltip")).textContent;
};

it("lks4_an_ended_link_stays_disabled_while_the_pointer_is_on_the_strip", async () => {
  const { app } = await mount({ servers: [server(3000, "Old")] });

  await waitFor(() => expect(names()).toEqual(["Old"]));
  fireEvent.pointerEnter(strip() ?? document.body);
  serversNow(app, []);
  await waitFor(() => expect(link(0).getAttribute("aria-disabled")).toBe("true"));
  expect(names()).toEqual(["Old"]);
  fireEvent.click(link(0));
  expect(app.openedTargets).toEqual([]);
  expect(await tipOf(link(0))).toBe("Server stopped");

  fireEvent.pointerLeave(strip() ?? document.body);
  await waitFor(() => expect(strip()).toBeNull());
});

it("lks4_an_ended_link_stays_while_focus_is_within_and_leaves_when_both_go", async () => {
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

  fireEvent.pointerEnter(strip() ?? document.body);
  fireEvent.focusOut(kept);
  expect(kept.isConnected).toBe(true);
  fireEvent.pointerLeave(strip() ?? document.body);
  await waitFor(() => expect(strip()).toBeNull());
});

it("lks4_a_new_link_joins_at_the_left_without_moving_the_others", async () => {
  const { app } = await mount({ pads: [needing("Draft", 1)], servers: [server(3000, "Old")] });

  await waitFor(() => expect(names()).toEqual(["Draft", "Old"]));
  fireEvent.pointerEnter(strip() ?? document.body);
  serversNow(app, [server(4000, "New")]);
  await waitFor(() => expect(names()).toEqual(["New", "Draft", "Old"]));
  expect(link(0).getAttribute("aria-disabled")).toBeNull();
  expect(link(1).getAttribute("aria-disabled")).toBeNull();
  expect(link(2).getAttribute("aria-disabled")).toBe("true");

  const { handlers } = app;

  handlers["pad.get"] = () => quiet("Draft");
  app.emit(event({ name: "pad.changed", data: { name: "Draft" } }));
  await waitFor(() => expect(link(1).getAttribute("aria-disabled")).toBe("true"));
  expect(names()).toEqual(["New", "Draft", "Old"]);
  expect(await tipOf(link(1))).toBe("Nothing left to do here");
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

it("lks5_names_show_for_every_link_or_for_none", async () => {
  const servers = [server(3000, "First server"), server(4000, "Second server")];

  await withPaneWidth(800, servers);
  await waitFor(() => expect(shown()).toEqual(["First server", "Second server"]));
  cleanup();

  await withPaneWidth(150, servers);
  await waitFor(() => expect(shown()).toEqual(["", ""]));
});

it("lks5_every_link_keeps_its_full_accessible_name", async () => {
  const servers = [server(3000, "First server"), server(4000, "Second server")];

  await withPaneWidth(800, servers);
  await waitFor(() => expect(names()).toEqual(["First server", "Second server"]));
  cleanup();

  await withPaneWidth(150, servers);
  await waitFor(() => expect(names()).toEqual(["First server", "Second server"]));
  expect(screen.getByRole("button", { name: "First server" })).toBeTruthy();
});
