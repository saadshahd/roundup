import { DisplayClockContext } from "../state/clock";
import type { JSX } from "@solidjs/web";
import { cleanup, render as renderWithoutClock, screen, waitFor } from "@solidjs/testing-library";
import { flush } from "solid-js";
import { showEverything, withScopeRow } from "../testing/showEverything";
import { afterEach, describe, expect, it } from "vitest";
import type { Pad } from "@contracts/pad/Pad";
import { connectProject, ConnectedProjectContext } from "../state/connectedProject";
import { createFakeApp } from "../testing/fakeApp";
import { Pads } from "./Pads";
import { usePadList } from "./padList";
import { deferred, openShelf, padOf, AGENT } from "./padsFixture";
import { ToastHost } from "../testing/toastHost";

const render = (view: () => JSX.Element) => renderWithoutClock(() => <DisplayClockContext value={() => () => 0}><ToastHost>{view()}</ToastHost></DisplayClockContext>);

afterEach(cleanup);

const READ_ATTEMPTS = 5;

describe("u38 empty Pads", () => {

  it("u4464_no_empty_view_before_the_first_answer_u38_pads_pad_list_answers", async () => {
    const app = createFakeApp();
    const pending = Promise.withResolvers<ReturnType<typeof padOf>[]>();

    app.handlers["pad.list"] = () => pending.promise;

    app.handlers["rail.tree"] = () => withScopeRow([]);
    app.handlers["pad.archived"] = () => [];
    const connected = await connectProject(app, { name: "p", path: "/p" }, () => false, () => 0);
    await showEverything(connected);

    render(() => (
      <ToastHost>
        <ConnectedProjectContext value={connected}>
          <Pads />
        </ConnectedProjectContext>
      </ToastHost>
    ));
    flush();

    expect(screen.queryByText("No Pads yet")).toBeNull();

    pending.resolve([]);

    expect(await screen.findByText("No Pads yet")).toBeTruthy();
  });

  it("u38_no_pads_yet_disappears_once_a_pad_exists", async () => {
    const { app, state } = await openShelf([]);

    await screen.findByText("No Pads yet");

    state.pads = [padOf("auth-notes", AGENT)];
    app.emit({ actor: AGENT, name: "pad.changed", data: { name: "auth-notes" } });

    await screen.findByText("auth-notes");
    expect(screen.queryByText("No Pads yet")).toBeNull();
  });

  it("u38_a_stale_first_pad_list_reply_never_sets_no_pads_yet_before_the_newest_one_lands", async () => {
    const app = createFakeApp();
    const replies: ReturnType<typeof deferred<Pad[]>>[] = [];

    app.handlers["pad.list"] = () => {
      const reply = deferred<Pad[]>();

      replies.push(reply);

      return reply.promise;
    };

    app.handlers["rail.tree"] = () => withScopeRow([]);
    app.handlers["pad.archived"] = () => [];
    const connected = await connectProject(app, { name: "p", path: "/p" }, () => false, () => 0);
    await showEverything(connected);

    let list!: ReturnType<typeof usePadList>;

    const Probe = () => { list = usePadList();

 return <Pads />; };

    render(() => (
      <ToastHost>
        <ConnectedProjectContext value={connected}>
          <Probe />
        </ConnectedProjectContext>
      </ToastHost>
    ));

    await waitFor(() => expect(replies.length).toBe(1));

    void list.reload();
    await waitFor(() => expect(replies.length).toBe(2));

    replies[0]?.resolve([]);
    await new Promise((done) => setTimeout(done, 0));

    expect(list.loaded()).toBe(false);

    replies[1]?.resolve([padOf("auth-notes", AGENT)]);

    await waitFor(() => expect(list.pads().map((pad) => pad.name)).toEqual(["auth-notes"]));
    expect(list.loaded()).toBe(true);
  });

  it("u38_a_stale_pad_list_failure_after_a_newer_empty_reply_leaves_no_pads_yet_alone", async () => {
    const app = createFakeApp();
    const replies: ReturnType<typeof deferred<Pad[]>>[] = [];

    app.handlers["pad.list"] = () => {
      const reply = deferred<Pad[]>();

      replies.push(reply);

      return reply.promise;
    };

    app.handlers["rail.tree"] = () => withScopeRow([]);
    app.handlers["pad.archived"] = () => [];
    const connected = await connectProject(app, { name: "p", path: "/p" }, () => false, () => 0);
    await showEverything(connected);

    let list!: ReturnType<typeof usePadList>;

    const Probe = () => { list = usePadList();

 return <Pads />; };

    render(() => (
      <ToastHost>
        <ConnectedProjectContext value={connected}>
          <Probe />
        </ConnectedProjectContext>
      </ToastHost>
    ));

    await waitFor(() => expect(replies.length).toBe(1));

    void list.reload();
    await waitFor(() => expect(replies.length).toBe(2));

    replies[1]?.resolve([]);
    await waitFor(() => expect(list.loaded()).toBe(true));

    replies[0]?.reject(new Error("stale boom"));
    await new Promise((done) => setTimeout(done, 0));

    expect(list.loaded()).toBe(true);
    expect(list.failure()).toBeNull();
  });

  it("u38_no_pads_yet_returns_once_the_last_pad_is_removed", async () => {
    const { app, state } = await openShelf([padOf("auth-notes", AGENT)]);

    await screen.findByText("auth-notes");

    state.pads = [];
    app.emit({ actor: AGENT, name: "pad.changed", data: { name: "auth-notes" } });

    expect(await screen.findByText("No Pads yet")).toBeTruthy();
    expect(screen.queryByText("auth-notes")).toBeNull();
  });

  it("u38_a_retry_after_a_failed_pad_list_keeps_the_failure_until_the_reply_arrives", async () => {
    const app = createFakeApp();
    const retry = deferred<Pad[]>();
    let calls = 0;

    app.handlers["pad.list"] = () => {
      calls += 1;

      return calls <= READ_ATTEMPTS ? Promise.reject(new Error("boom")) : retry.promise;
    };

    app.handlers["rail.tree"] = () => withScopeRow([]);
    app.handlers["pad.archived"] = () => [];
    const connected = await connectProject(app, { name: "p", path: "/p" }, () => false, () => 0);
    await showEverything(connected);

    render(() => (
      <ToastHost>
        <ConnectedProjectContext value={connected}>
          <Pads />
        </ConnectedProjectContext>
      </ToastHost>
    ));

    await screen.findByText("Pads could not load.");

    expect(calls).toBe(READ_ATTEMPTS);

    app.emit({ actor: AGENT, name: "pad.changed", data: { name: "auth-notes" } });
    await waitFor(() => expect(calls).toBe(READ_ATTEMPTS + 1));

    expect(screen.getByText("Pads could not load.")).toBeTruthy();

    retry.resolve([]);

    await screen.findByText("No Pads yet");
    expect(screen.queryByText("Pads could not load.")).toBeNull();
    expect(calls).toBe(READ_ATTEMPTS + 1);
  });

  it("u38_a_failed_initial_pad_list_shows_its_message_not_no_pads_yet", async () => {
    const app = createFakeApp();

    app.handlers["pad.list"] = () => {
      throw new Error("daemon says no");
    };

    app.handlers["rail.tree"] = () => withScopeRow([]);
    app.handlers["pad.archived"] = () => [];
    const connected = await connectProject(app, { name: "p", path: "/p" }, () => false, () => 0);
    await showEverything(connected);

    render(() => (
      <ToastHost>
        <ConnectedProjectContext value={connected}>
          <Pads />
        </ConnectedProjectContext>
      </ToastHost>
    ));

    expect(await screen.findByText("Pads could not load.")).toBeTruthy();
    expect(screen.getByRole("button", { name: "Retry" })).toBeTruthy();
    expect(screen.queryByText("No Pads yet")).toBeNull();
  });
});
