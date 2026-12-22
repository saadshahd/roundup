import {
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import { createFakeApp } from "../testing/fakeApp";
import { RequestedApp as App } from "../testing/requestedApp";
import { copy as windowCopy } from "../window/copy";
import { copy as appCopy } from "./copy";
import { DAEMON_STUCK, RpcError } from "./seam";

const PATH = "/work/payments-api";

const openApp = async () => {
  const app = createFakeApp();

  app.opened.project = { name: "payments-api", path: PATH };

  const { container } = render(() => (
    <App app={app} reducedMotion={() => false} clock={() => 0} />
  ));

  await waitFor(() => expect(container.querySelector(".pane")).not.toBeNull());

  return app;
};

const updates = () => within(screen.getByRole("region", { name: "Updates" }));

afterEach(cleanup);

it("rl11661b_a_daemon_ended_for_silence_is_named_while_its_project_reopens", async () => {
  const app = await openApp();

  app.exitDaemon({ code: null, recovery: "waiting", reason: "not-responding" });

  expect(await updates().findByText(appCopy.daemonNotResponding)).toBeTruthy();
  expect(screen.queryByRole("button", { name: windowCopy.reopen })).toBeNull();
});

it("rl11661e_a_stuck_daemon_is_stopped_only_by_the_users_click_and_the_project_opens", async () => {
  const app = await openApp();
  const opened: string[] = [];
  const open = app.openProject;

  app.openProject = (path) => (opened.push(path), open(path));
  app.opened.failure = new RpcError(DAEMON_STUCK, "the Daemon does not answer");
  app.exitDaemon({ code: 1 });
  fireEvent.click(updates().getByRole("button", { name: windowCopy.reopen }));

  const stop = await updates().findByRole("button", {
    name: windowCopy.stopStuckDaemon,
  });

  expect(updates().getByText(appCopy.daemonNotResponding)).toBeTruthy();
  expect(app.stoppedDaemons).toEqual([]);

  fireEvent.click(stop);

  await waitFor(() =>
    expect(
      screen.queryByRole("button", { name: windowCopy.stopStuckDaemon }),
    ).toBeNull(),
  );
  expect(app.stoppedDaemons).toEqual([PATH]);
  expect(opened).toEqual([PATH, PATH]);
});

it("rl11661e_a_first_open_of_a_locked_project_offers_the_stop", async () => {
  const app = createFakeApp();

  app.chooser.path = "/work/locked";
  app.opened.failure = new RpcError(DAEMON_STUCK, "the Daemon does not answer");
  render(() => <App app={app} reducedMotion={() => false} clock={() => 0} />);
  fireEvent.click(await screen.findByRole("button", { name: "Choose Project…" }));

  fireEvent.click(await screen.findByRole("button", { name: windowCopy.stopStuckDaemon }));

  await waitFor(() => expect(app.stoppedDaemons).toEqual(["/work/locked"]));
  await waitFor(() => expect(screen.queryByRole("button", { name: windowCopy.stopStuckDaemon })).toBeNull());
});
