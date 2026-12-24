import { cleanup, fireEvent, waitFor } from "@solidjs/testing-library";
import { createRoot } from "solid-js";
import * as Solid from "solid-js";
import { afterEach, expect, it, vi } from "vitest";
import { routeWebLinks } from "../app/webLinks";
import { USER } from "../testing/nodes";
import { watchNativeOpen } from "../window/nativeOpen";
import { openPad, openShelf, padOf } from "./padsFixture";

afterEach(cleanup);

it("u6451b_a_pad_link_opens_through_open_target_once", async () => {
  const { app } = await openShelf([padOf("note", USER, "see [the site](https://example.com) now")]);
  const field = await openPad("note");
  const calls: unknown[] = [];
  const stop = routeWebLinks(document, { openTarget: async target => { calls.push(target); } });

  const before = location.href;

  const link = await waitFor(() => {
    const anchor = field.querySelector<HTMLAnchorElement>("a[href]");
    expect(anchor).not.toBeNull();

    return anchor!;
  });

  expect(fireEvent.click(link)).toBe(false);
  stop();
  expect(calls).toEqual([{ kind: "url", url: "https://example.com/" }]);
  expect(location.href).toBe(before);
  expect(field.value).toBe("see [the site](https://example.com) now");
  expect(app.calls.filter(call => call.method === "pad.write")).toHaveLength(0);
});

it("u6451a_a_printed_link_is_left_to_its_own_handler", () => {
  const calls: unknown[] = [];
  const stop = routeWebLinks(document, { openTarget: async target => { calls.push(target); } });
  const printed = document.body.appendChild(document.createElement("a"));

  printed.className = "target-link";
  printed.href = "https://example.com/";
  fireEvent.click(printed);
  fireEvent(printed, new MouseEvent("auxclick", { bubbles: true, cancelable: true, button: 2 }));
  stop();
  printed.remove();
  expect(calls).toEqual([]);
});

it("u365d_a_pad_roundup_link_opens_through_watch_native_open_once", async () => {
  const { app, connected } = await openShelf([padOf("note", USER, "see [the plan](roundup://pad/plan) now")]);
  const field = await openPad("note");
  const openTargets: unknown[] = [];

  app.add(connected.project.path);
  app.handlers["link.read"] = () => ({ kind: "pad", id: "plan", pad: padOf("plan", USER, "planned") });

  const fail = vi.fn();
  const stopWebLinks = routeWebLinks(document, { openTarget: async target => { openTargets.push(target); } });

  const stopNativeOpen = createRoot(dispose => {
    watchNativeOpen({
      solid: Solid,
      app,
      projects: { active: () => connected.project.path, select: vi.fn(), open: vi.fn() },
      connectionOf: () => connected,
      item: () => document.createElement("div"),
      walk: () => document.createElement("div"),
      fail,
      openShelf: vi.fn(), leaveSettings: vi.fn(),
    });

    return dispose;
  });

  const before = location.href;

  try {
    const link = await waitFor(() => {
      const anchor = field.querySelector<HTMLAnchorElement>("a[href]");
      expect(anchor).not.toBeNull();

      return anchor!;
    });

    expect(link.getAttribute("href")).toBe("roundup://pad/plan");
    expect(link.hasAttribute("data-native-link")).toBe(false);
    expect(fireEvent.click(link)).toBe(false);
    await waitFor(() => expect(app.calls.filter(call => call.method === "link.read").map(call => call.params)).toEqual([{ url: "roundup://pad/plan?project=project-0000000000000000" }]));
    expect(fail.mock.calls.filter(([message]) => message !== null)).toEqual([]);
    expect(openTargets).toEqual([]);
    expect(location.href).toBe(before);
    expect(app.calls.filter(call => call.method === "pad.write")).toHaveLength(0);
  } finally {
    stopNativeOpen();
    stopWebLinks();
  }
});
