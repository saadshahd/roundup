// @vitest-environment jsdom
import { cleanup, render, waitFor } from "@solidjs/testing-library";
import { afterAll, afterEach, beforeAll, expect, it } from "vitest";
import { DrawerHost } from "../drawer/DrawerHost";
import { Pads } from "../pads/Pads";
import { createNow, DisplayClockContext } from "../state/clock";
import { connectProject, ConnectedProjectContext } from "../state/connectedProject";
import { ToastHost } from "./toastHost";
import { createServedApp } from "./realSeam";
import { startRealDaemon, type StartedDaemon } from "./realDaemonFixture";

// PA5: keep the real Daemon: the fake cannot show that its `pad.changed` and `pad.list` carry a need into the For you section.
let real: StartedDaemon;

beforeAll(async () => { real = await startRealDaemon({}); }, 120_000);

afterAll(async () => { await real?.stop(); });

afterEach(() => { cleanup(); localStorage.clear(); });

it("pa5_an_agent_need_set_through_the_daemon_lists_the_pad_in_for_you", async () => {
  const app = createServedApp(real.base);
  const connected = await connectProject(app, { name: "real", path: real.dir }, () => true, () => Date.now());

  await app.rpc("pad.create", { name: "plan", text: "one", visibility: "shown" });
  render(() => {
    const now = createNow(() => 0, () => false);

    return <DisplayClockContext value={now.subscribe}><ToastHost><ConnectedProjectContext value={connected}><div class="shelf"><Pads /></div><DrawerHost drawer={connected.drawer} reducedMotion={() => true} /></ConnectedProjectContext></ToastHost></DisplayClockContext>;
  });

  const needing = () => [...document.querySelectorAll<HTMLElement>("[data-pad-need]")].map(row => row.getAttribute("data-pad-need"));

  await waitFor(() => expect(document.querySelector(".pads-count-line")).not.toBeNull(), { timeout: 20_000 });
  expect(needing()).toEqual([]);

  await app.rpc("pad.need", { name: "plan", kind: "read", why: "Review the plan" });
  await waitFor(() => expect(needing()).toEqual(["plan"]), { timeout: 20_000 });
}, 90_000);
