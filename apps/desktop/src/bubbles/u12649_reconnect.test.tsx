import { cleanup, render, waitFor } from "@solidjs/testing-library";
import { flush } from "solid-js";
import { afterEach, beforeEach, expect, it } from "vitest";
import type { TerminalInfo } from "@contracts/terminal/TerminalInfo";
import { RequestedApp as App } from "../testing/requestedApp";
import { createFakeApp } from "../testing/fakeApp";
import { info, workstream } from "../testing/nodes";
import { fakeEmulators } from "../terminal/paneHarness";
import { placesStorage } from "./places";

const shell = (id: string, title: string, owner = "/p") => info(id, { owner, title, incarnation: title });

const places = { 1: { x: 16, y: 16, w: 600, h: 300, min: true }, 2: { x: 48, y: 64, w: 640, h: 320, min: false }, 3: { x: 32, y: 16, w: 600, h: 300, min: true } };

const open = () => [...document.querySelectorAll<HTMLElement>(".bubble:not([hidden])")].map(bubble => [bubble.dataset.bubble, bubble.querySelector(".bubble-name")?.textContent]);

const mount = async (terminals: TerminalInfo[]) => {
  const app = createFakeApp();
  const { factory, made } = fakeEmulators();

  placesStorage("/p").write(places);
  app.opened.project = { name: "project", path: "/p" };
  app.handlers["rail.tree"] = () => [workstream("w")];
  app.handlers["terminal.list"] = () => terminals;
  app.handlers["terminal.snapshot"] = () => ({ cols: 100, rows: 30, after: 0, data: "" });
  app.handlers["terminal.resize"] = () => null;
  app.handlers["terminal.write"] = () => null;
  render(() => <App app={app} reducedMotion={() => true} clock={() => 0} createEmulator={factory} />);
  await waitFor(() => expect(document.querySelectorAll(".terminal-tab-pair")).toHaveLength(terminals.length));

  const restart = async (listed: TerminalInfo[]) => {
    const connections = app.subscribed.length;

    app.exitDaemon({ code: null, recovery: "waiting" });
    app.handlers["terminal.list"] = () => listed;
    app.exitDaemon({ code: null, recovery: "connecting" });
    await waitFor(() => expect(app.subscribed.length).toBeGreaterThan(connections));
  };

  return { app, made, restart };
};

const typed = (app: ReturnType<typeof createFakeApp>) => app.calls.flatMap(call => call.method === "terminal.write" ? [call.params] : []);

beforeEach(() => { window.localStorage.clear(); window.sessionStorage.clear(); });

afterEach(cleanup);

it("u12649g_an_open_bubble_follows_its_shell_onto_the_new_connection", async () => {
  const { app, made, restart } = await mount([shell("1", "one"), shell("2", "two"), shell("3", "three")]);

  await waitFor(() => expect(open()).toEqual([["2", "two"]]));
  made.get("2")?.focus();
  flush();
  await restart([shell("1", "two"), shell("2", "three")]);
  await waitFor(() => expect(open()).toEqual([["1", "two"]]));
  expect(placesStorage("/p").read()).toEqual({ 1: places[2], 2: places[3] });

  await waitFor(() => expect(document.activeElement).toBe(made.get("1")?.host?.firstElementChild));
  made.get("1")?.type(Uint8Array.of(120));
  await waitFor(() => expect(typed(app)).toEqual([expect.objectContaining({ id: "1" })]));

  await waitFor(() => expect(app.outputSubscriptions.filter(({ id, released }) => id === "1" && !released)).toHaveLength(1));
  app.emitOutput("1", "echoed");
  await waitFor(() => expect(made.get("1")?.written.map(bytes => new TextDecoder().decode(bytes)).join("")).toContain("echoed"));
});

it("u12649g_a_bubble_whose_shell_ended_closes_and_focus_leaves_with_it", async () => {
  const { app, made, restart } = await mount([shell("1", "one"), shell("2", "two"), shell("3", "three")]);

  await waitFor(() => expect(open()).toEqual([["2", "two"]]));
  made.get("2")?.focus();
  flush();
  await restart([shell("1", "one"), shell("2", "three")]);
  await waitFor(() => expect(document.querySelectorAll(".terminal-tab-pair")).toHaveLength(2));
  await waitFor(() => expect(document.activeElement?.closest("[data-bubble]")?.getAttribute("data-bubble")).toBe("2"));
  expect(open()).toEqual([]);
  expect(placesStorage("/p").read()).toEqual({ 1: places[1], 2: places[3] });
  expect(typed(app)).toEqual([]);
});

it("u12649g_a_bubble_opened_at_the_project_root_stays_there", async () => {
  const { app, restart } = await mount([shell("1", "one")]);
  const before = shell("1", "one");
  const opened = shell("4", "four", "w");

  app.handlers["terminal.open"] = () => {
    app.handlers["terminal.list"] = () => [before, opened];

    return { terminal_id: "4" };
  };

  document.querySelector<HTMLElement>(".terminal-new")?.click();
  await waitFor(() => expect(open()).toEqual([["4", "four"]]));
  await restart([before, { ...opened, id: "2" }]);
  await waitFor(() => expect(open()).toEqual([["2", "four"]]));
});

it("u12649g_saved_places_read_after_a_missed_restart_follow_their_shells", async () => {
  const store = placesStorage("/p");

  store.number([shell("1", "one"), shell("2", "two"), shell("3", "three")]);
  await mount([shell("1", "two"), shell("2", "three")]);
  await waitFor(() => expect(open()).toEqual([["1", "two"]]));
  expect(store.read()).toEqual({ 1: places[2], 2: places[3] });
});
