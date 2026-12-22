import { copy as windowCopy } from "../window/copy";
import { copy as appCopy } from "./copy";
import type { RailNode } from "@contracts/agent/RailNode";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@solidjs/testing-library";
import { flush } from "solid-js";
import { afterEach, describe, expect, it } from "vitest";
import { RequestedApp as App } from "../testing/requestedApp";
import { RpcError } from "./seam";
import { createFakeApp } from "../testing/fakeApp";
import { info, node, terminal } from "../testing/nodes";
import { fakeEmulators } from "../terminal/paneHarness";
import type { FakeApp } from "../testing/fakeApp";

const REGIONS = ["rail.tree", "terminal.list", "todo.list", "pad.list"] as const;

const openApp = async () => {
  const app = createFakeApp();

  app.opened.project = { name: "payments-api", path: "/work/payments-api" };

  const { container } = render(() => <App app={app} reducedMotion={() => false} clock={() => 0} />);

  await waitFor(() => expect(container.querySelector(".pane")).not.toBeNull());

  return { app, toasts: () => screen.getByRole("region", { name: "Updates" }) };
};

const callsOf = (app: FakeApp, method: string) => app.calls.filter((call) => call.method === method).length;

const reopen = (toasts: HTMLElement) => fireEvent.click(within(toasts).getByRole("button", { name: windowCopy.reopen }));

afterEach(cleanup);

describe("u37 Reopen after the Daemon exits", () => {
  it("u37_reopen_shows_after_the_exit_text_and_not_before", async () => {
    const { app, toasts } = await openApp();

    expect(screen.queryByRole("button", { name: windowCopy.reopen })).toBeNull();

    app.exitDaemon({ code: 1 });

    expect(within(toasts()).getByText(appCopy.daemonExit("exited 1"), { selector: ".ink" })).toBeTruthy();
    expect(within(toasts()).getByRole("button", { name: windowCopy.reopen })).toBeTruthy();
  });

  it("u37_an_exit_during_connection_stays_actionable", async () => {
    const app = createFakeApp();
    app.opened.project = { name: "payments-api", path: "/work/payments-api" };
    let release!: (nodes: RailNode[]) => void;
    let requested!: () => void;
    const reading = new Promise<void>(done => { requested = done; });
    app.handlers["rail.tree"] = () => new Promise(resolve => {
      release = resolve;
      requested();
    });
    render(() => <App app={app} reducedMotion={() => false} clock={() => 0} />);
    await reading;

    app.exitDaemon({ code: 1 });
    release([node("kept", { name: "Connected work" })]);
    await screen.findByText("Connected work");

    expect(screen.getByRole("button", { name: windowCopy.reopen })).toBeTruthy();
  });

  it("u37_clicking_reopen_calls_open_project_with_the_project_path", async () => {
    const { app, toasts } = await openApp();
    const paths: string[] = [];
    const open = app.openProject;

    app.openProject = (path) => (paths.push(path), open(path));
    app.exitDaemon({ code: 1 });
    reopen(toasts());

    expect(paths).toEqual(["/work/payments-api"]);
  });

  it("u37_success_restores_the_header_and_enables_the_controls", async () => {
    const { app, toasts } = await openApp();

    app.exitDaemon({ code: 1 });
    reopen(toasts());

    await waitFor(() => expect(screen.queryByRole("button", { name: windowCopy.reopen })).toBeNull());

    await waitFor(() => expect(screen.getAllByRole("button", { name: /^(New Workstream|Create)$/ }).length).toBeGreaterThan(0));

    for (const button of screen.getAllByRole("button", { name: /^(New Workstream|Create)$/ })) {
      expect(button.matches('[aria-disabled="true"]')).toBe(false);
    }
  });

  it("u37_success_refetches_every_region_and_subscribes_again", async () => {
    const { app, toasts } = await openApp();
    const subscribed = { count: 0 };
    const subscribe = app.subscribe;

    app.subscribe = (...args) => (subscribed.count++, subscribe(...args));

    const before = REGIONS.map((method) => callsOf(app, method));

    app.exitDaemon({ code: 1 });
    reopen(toasts());

    await waitFor(() => expect(subscribed.count).toBe(1));
    await waitFor(() => REGIONS.forEach((method, index) => expect(callsOf(app, method)).toBeGreaterThan(before[index]!)));
  });

  it("u37_the_rail_shows_the_new_daemons_tree_never_a_mix", async () => {
    const { app, toasts } = await openApp();

    app.handlers["rail.tree"] = () => [node("old", { name: "old-agent" })];
    app.exitDaemon({ code: 1 });
    app.handlers["rail.tree"] = () => [node("new", { name: "new-agent" })];
    reopen(toasts());

    await waitFor(() => expect(screen.queryByText("new-agent")).not.toBeNull());

    expect(screen.queryByText("old-agent")).toBeNull();
  });

  it("u37_a_failed_reopen_shows_the_message_in_ink_and_offers_reopen_again", async () => {
    const { app, toasts } = await openApp();

    app.exitDaemon({ code: 1 });
    const failure = new RpcError(-32603, "rupd stayed silent");
    app.opened.failure = failure;
    reopen(toasts());

    await waitFor(() => expect(within(toasts()).queryByText(failure.message, { selector: ".ink" })).not.toBeNull());

    expect(screen.queryByText(appCopy.daemonExit("exited 1"))).toBeNull();
    expect(within(toasts()).getByRole("button", { name: windowCopy.reopen })).not.toBeNull();
  });

  it("u37_the_pane_works_again_after_a_successful_reopen", async () => {
    const app = createFakeApp();
    const { factory, made } = fakeEmulators();

    app.opened.project = { name: "payments-api", path: "/work/payments-api" };
    app.handlers["rail.tree"] = () => [terminal("a")];
    app.handlers["terminal.list"] = () => [info("t-a")];
    app.handlers["terminal.write"] = () => null;

    render(() => <App app={app} reducedMotion={() => false} clock={() => 0} createEmulator={factory} />);
    await screen.findByText("a");

    app.exitDaemon({ code: 1 });
    reopen(screen.getByRole("region", { name: "Updates" }));
    await waitFor(() => expect(screen.queryByRole("button", { name: windowCopy.reopen })).toBeNull());

    const row = (await screen.findByText("a")).closest<HTMLElement>(".rail-row")!;

    row.focus();
    fireEvent.click(row);
    await waitFor(() => expect(made.get("t-a")?.host).not.toBeNull());
    made.get("t-a")!.type(Uint8Array.of(3));

    await waitFor(() => expect(callsOf(app, "terminal.write")).toBe(1));
  });

  it("u37_a_second_click_while_a_reopen_is_starting_asks_for_one_daemon", async () => {
    const { app, toasts } = await openApp();
    const asked = { count: 0 };
    const open = app.openProject;

    app.openProject = (path) => (asked.count++, open(path));
    app.exitDaemon({ code: 1 });
    reopen(toasts());
    flush();
    reopen(toasts());

    expect(asked.count).toBe(1);
    expect(within(toasts()).getByRole("button", { name: windowCopy.reopen }).matches('[aria-disabled="true"]')).toBe(true);
  });

  it("u37_a_reopen_after_a_failed_one_can_succeed", async () => {
    const { app, toasts } = await openApp();

    app.exitDaemon({ code: 1 });
    const failure = new RpcError(-32603, "rupd stayed silent");
    app.opened.failure = failure;
    reopen(toasts());
    await waitFor(() => expect(within(toasts()).queryByText(failure.message, { selector: ".ink" })).not.toBeNull());

    app.opened.failure = null;
    reopen(toasts());

    await waitFor(() => expect(screen.queryByRole("button", { name: windowCopy.reopen })).toBeNull());
  });
});
