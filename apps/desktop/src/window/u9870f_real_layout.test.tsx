import { cleanup, fireEvent, render, screen, waitFor } from "@solidjs/testing-library";
import { flush } from "solid-js";
import { readFileSync } from "node:fs";
import { afterEach, expect, it } from "vitest";
import { RequestedApp as App } from "../testing/requestedApp";
import { createFakeApp } from "../testing/fakeApp";
import type { ConnectedProject } from "../state/connectedProject";
import type { NativeOpen } from "../app/seam";
import { padOf, AGENT } from "../pads/padsFixture";
import { STACK_BASE, surfaceRank, topSurface } from "../state/surfaceStack";
import "./nativeOpen";

afterEach(() => { cleanup(); localStorage.clear(); sessionStorage.clear(); });

const layer = (name: string) => Number(new RegExp(`--layer-${name}: (\\d+);`).exec(readFileSync(`${__dirname}/../tokens.css`, "utf8"))?.[1]);

const zOf = (node: HTMLElement) => Number(node.style.zIndex);

const found = (selector: string) => {
  const node = document.querySelector<HTMLElement>(selector);

  if (!node) throw new Error(`no ${selector}`);

  return node;
};

it("u9870f_the_real_layout_orders_settings_centre_and_drawer", async () => {
  const app = createFakeApp();
  app.add("/project");
  app.handlers["rail.tree"] = () => [];
  app.handlers["terminal.list"] = () => [];
  app.handlers["link.read"] = () => ({ kind: "pad", id: "plan", pad: padOf("plan", AGENT, "text") });
  let receive: ((request: NativeOpen) => void) | undefined;

  app.onNativeOpen = listener => {
    receive = listener;

    return () => {};
  };

  let connected: ConnectedProject | undefined;

  render(() => <App app={app} reducedMotion={() => true} clock={() => 0} prepareIdle={open => { connected = open; }} />);
  await waitFor(() => expect(connected).toBeDefined());
  await connected?.rail.settled();
  await waitFor(() => expect(receive).toBeDefined());

  fireEvent.keyDown(window, { key: ",", code: "Comma", metaKey: true });
  const settings = await screen.findByRole("region", { name: "Settings" });
  connected?.drawer.open(() => <p>drawer body</p>, "key");
  receive?.({ kind: "link", url: "roundup://pad/plan" });
  await waitFor(() => expect(document.querySelector('.pad-centre[data-open="true"]')).not.toBeNull());
  flush();
  const centre = found("[data-layout-panel=centre]");
  const drawer = found('.drawer[data-open="true"]');
  const ids = ["settings", "centre", "drawer", "pad"] as const;

  for (const [id, node, press] of [["settings", settings, settings], ["centre", centre, centre], ["drawer", drawer, drawer]] as const) {
    fireEvent.pointerDown(press);
    flush();
    expect(topSurface()).toBe(id);
    expect(zOf(node)).toBe(STACK_BASE + surfaceRank(id));

    for (const other of ids) if (other !== id && surfaceRank(other) > 0) expect(surfaceRank(id)).toBeGreaterThan(surfaceRank(other));

    for (const tier of ["dialog", "menu", "tooltip", "toast"]) expect(layer(tier)).toBeGreaterThan(zOf(node));
  }
});
