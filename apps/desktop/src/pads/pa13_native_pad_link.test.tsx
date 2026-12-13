import { cleanup, render, waitFor } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import { RequestedApp as App } from "../testing/requestedApp";
import { createFakeApp } from "../testing/fakeApp";
import type { ConnectedProject } from "../state/connectedProject";
import type { NativeOpen } from "../app/seam";
import { padOf, AGENT } from "./padsFixture";
import "../window/nativeOpen";

afterEach(() => { cleanup(); localStorage.clear(); sessionStorage.clear(); });

it("pa13_a_native_pad_link_opens_in_the_centre_and_opens_no_drawer", async () => {
  const app = createFakeApp();
  app.add("/project");
  const pad = padOf("plan", AGENT, "text");
  app.handlers["rail.tree"] = () => [];
  app.handlers["terminal.list"] = () => [];
  app.handlers["link.read"] = () => ({ kind: "pad", id: "plan", pad, section: null });
  let receive: ((request: NativeOpen) => void) | undefined;
  app.onNativeOpen = listener => { receive = listener;

 return () => {}; };

  let connected!: ConnectedProject;
  render(() => <App app={app} reducedMotion={() => true} clock={() => 0} prepareIdle={open => { connected = open; }} />);
  await waitFor(() => expect(connected).toBeDefined());
  await connected.rail.settled();
  await waitFor(() => expect(receive).toBeDefined());

  receive?.({ kind: "link", url: "roundup://pad/plan" });

  await waitFor(() => expect(document.querySelector('.pad-centre[data-open="true"]')).not.toBeNull());
  expect(connected.padCentre.current()?.name).toBe("plan");
  expect(document.querySelector('.drawer[data-open="true"]')).toBeNull();
});
