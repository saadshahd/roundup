import { cleanup, fireEvent, render, screen, waitFor } from "@solidjs/testing-library";
import { flush } from "solid-js";
import { afterEach, expect, it } from "vitest";
import type { Pad } from "@contracts/pad/Pad";
import type { Server } from "@contracts/servers/Server";
import { padReadStorage } from "../pads/padRead";
import { ConnectedProjectContext, connectProject } from "../state/connectedProject";
import { createFakeApp } from "../testing/fakeApp";
import { door, event } from "../testing/nodes";
import { copy } from "./copy";
import { LinkStrip } from "./LinkStrip";

afterEach(cleanup);

const needing = (name: string): Pad => ({ incarnation: `${name}-1`, name, text: "x", updated_at: 0, revision: 1, home: "a", creator: { kind: "agent", id: "a", parent: null }, visibility: "shown", need: { kind: "read", why: "read it", by: { kind: "agent", id: "gone", parent: null }, at: 1 } });

const vite: Server = { url: "http://localhost:5173/", name: "vite" };

const unnamed: Server = { url: "http://localhost:3000/", name: null };

const mount = async (setup: { pads?: Pad[]; servers?: Server[] } = {}) => {
  const app = createFakeApp();

  app.handlers["rail.tree"] = () => [door("a", "idle", "waiting")];
  app.handlers["pad.list"] = () => setup.pads ?? [];
  app.handlers["agent.servers"] = () => ({ servers: setup.servers ?? [] });
  padReadStorage("/p").write({});

  const connected = await connectProject(app, { name: "p", path: "/p" }, () => false, () => 0);

  render(() => <ConnectedProjectContext value={connected}><div class="pane-body"><LinkStrip active={() => true} /></div></ConnectedProjectContext>);
  await connected.rail.settled();
  connected.rail.select("a");
  flush();

  return app;
};

const serversNow = (app: ReturnType<typeof createFakeApp>, servers: Server[]) => app.emit(event({ name: "agent.servers", data: { id: "a", list: { servers } } }));

it("lks1_the_strip_shows_a_pad_while_it_needs_the_user_and_a_server_while_it_runs", async () => {
  await mount({ pads: [needing("Plan")], servers: [vite] });
  await waitFor(() => expect(screen.getAllByRole("button").map(each => each.getAttribute("aria-label"))).toEqual(["Plan", "vite"]));
});

it("lks1_with_neither_a_pad_to_read_nor_a_server_no_strip_is_drawn", async () => {
  const app = await mount();

  await waitFor(() => expect(app.calls.some(call => call.method === "agent.servers")).toBe(true));
  expect(screen.queryByRole("group", { name: copy.region })).toBeNull();
});

it("lks1_a_server_event_adds_and_removes_the_server", async () => {
  const app = await mount();

  serversNow(app, [vite]);
  await waitFor(() => expect(screen.getAllByRole("button")).toHaveLength(1));
  serversNow(app, []);
  await waitFor(() => expect(screen.queryByRole("group", { name: copy.region })).toBeNull());
});

it("lks4_an_ended_link_stays_struck_through_while_the_pointer_is_on_the_strip_and_leaves_with_it", async () => {
  const app = await mount({ servers: [vite, unnamed] });
  const strip = await screen.findByRole("group", { name: copy.region });

  fireEvent(strip, new Event("pointerenter"));
  serversNow(app, [unnamed]);
  await waitFor(() => expect(screen.getByRole("button", { name: "vite" }).getAttribute("aria-disabled")).toBe("true"));
  expect(screen.getAllByRole("button").filter(button => button.getAttribute("aria-disabled") === "true")).toHaveLength(1);
  fireEvent(strip, new Event("pointerleave"));
  await waitFor(() => expect(screen.getAllByRole("button")).toHaveLength(1));
});

it("lks4_an_ended_link_does_not_open", async () => {
  const app = await mount({ servers: [vite, unnamed] });
  const strip = await screen.findByRole("group", { name: copy.region });

  fireEvent(strip, new Event("pointerenter"));
  serversNow(app, [unnamed]);
  await waitFor(() => expect(screen.getByRole("button", { name: "vite" }).getAttribute("aria-disabled")).toBe("true"));
  fireEvent.click(screen.getByRole("button", { name: "vite" }));
  expect(app.openedTargets).toEqual([]);
});

it("lks5_a_server_link_opens_its_url_and_an_unnamed_one_is_named_by_its_port", async () => {
  const app = await mount({ servers: [vite, unnamed] });

  fireEvent.click(await screen.findByRole("button", { name: ":3000" }));
  expect(app.openedTargets).toEqual([{ kind: "url", url: "http://localhost:3000/" }]);
});
