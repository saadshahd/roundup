import { cleanup, fireEvent, screen, waitFor } from "@solidjs/testing-library";
import { afterEach, beforeEach, expect, it } from "vitest";
import type { RailNode } from "@contracts/agent/RailNode";
import type { CurrentPanel } from "@contracts/extension/CurrentPanel";
import type { Element } from "@contracts/extension/Element";
import { routeWebLinks } from "../app/webLinks";
import { mountCentre } from "../testing/centreFixture";
import { event } from "../testing/nodes";
import { agent } from "../testing/nodes";

afterEach(cleanup);

let seen = 0;

let dir = "/hum0";

let extension: RailNode;

beforeEach(() => {
  seen += 1;
  dir = `/hum${seen}`;
  extension = { id: `ext:${dir}`, name: "hum", parent: null, order: 0, kind: "extension", state: "running", health: null, panel: true };
});

const MARKS = ["done", "now", "now-yours", "failed", "next", "optional"] as const;

const elements = () => ({
  root: { kind: "stack", children: ["fold", "later"] },
  fold: { kind: "fold", heading: "Waiting on you", count: 1, children: ["w1"] },
  later: { kind: "fold", heading: "Landed", count: 1, children: ["w2"] },
  w1: { kind: "wait-row", icon: "clock", title: "#7 Ship it", children: ["path", "facts"], mark: "now-yours", sentence: "Review is asked for", holder: "You", age: Date.now() - 3 * 60_000 },
  w2: { kind: "wait-row", icon: "clock", title: "#8 Tidy", children: [], mark: "done" },
  path: { kind: "path", steps: [
    ...MARKS.map(mark => ({ mark, name: `step ${mark}` })),
    { mark: "done", name: "look", action: { name: "look", args: {} } },
    { mark: "done", name: "open it", action: { name: "open", args: {}, open: { agent: "a1" } } },
    { mark: "done", name: "merged", link: { text: "PR 12", url: "https://github.com/saadshahd/roundup/pull/12" } },
  ] },
  facts: { kind: "facts", rows: [{ label: "Branch", value: "build/x" }] },
} satisfies Record<string, Element>);

const shown = (render: string): CurrentPanel => ({ dir, render, panel: { root: "root", elements: elements() } });

const mount = () => mountCentre([extension, agent("a1", "idle", "", { parent: null })], { select: extension.id, prepare: app => {
  app.handlers["panel.read"] = () => shown("r1");
  app.handlers["panel.click"] = () => null;
} });

const trigger = (name: string) => screen.findByRole("button", { name: new RegExp(name) });

it("hu154_each_mark_has_a_reader_text", async () => {
  await mount();
  await (await trigger("Waiting on you")).click();
  await screen.findByRole("list", { name: "Progress" });

  for (const text of ["Done", "Now", "Now, yours", "Failed", "Next"]) expect(screen.getAllByRole("img", { name: text }).length).toBeGreaterThan(0);

  expect(document.querySelectorAll(".panel-meta").length).toBeGreaterThan(0);
});

it("hu154_a_step_action_runs_once", async () => {
  const { app, connected } = await mount();

  await screen.findByRole("list", { name: "Progress" });
  fireEvent.click(screen.getByRole("button", { name: "look" }));
  fireEvent.click(screen.getByRole("button", { name: "look" }));
  await waitFor(() => expect(app.calls.filter(call => call.method === "panel.click")).toHaveLength(1));
  expect(app.calls.find(call => call.method === "panel.click")).toMatchObject({ params: { element: "path#6" } });

  fireEvent.click(screen.getByRole("button", { name: "open it" }));
  expect(connected.rail.selected()).toBe("a1");
});

it("hu154_a_link_opens_in_the_browser", async () => {
  const opened: unknown[] = [];
  const stop = routeWebLinks(document, { openTarget: async target => { opened.push(target); } });

  await mount();
  fireEvent.click(await screen.findByRole("link", { name: "PR 12" }));
  stop();
  expect(opened).toEqual([{ kind: "url", url: "https://github.com/saadshahd/roundup/pull/12" }]);
});

it("hu154_a_fold_opens_in_place", async () => {
  await mount();

  const landed = await trigger("Landed");

  expect(screen.queryByText(/Tidy/)).toBeNull();
  fireEvent.click(landed);
  expect(await screen.findByText(/Tidy/)).toBeTruthy();
  expect(screen.queryByText(/Ship it/)).toBeNull();
});

it("hu154_an_open_fold_stays_open_on_redraw", async () => {
  const { app } = await mount();

  fireEvent.click(await trigger("Landed"));
  await screen.findByText(/Tidy/);
  app.handlers["panel.read"] = () => shown("r2");
  app.emit(event({ name: "panel.changed", data: { dir, render: "r2" } }));
  await waitFor(() => expect(document.querySelector(".extension-panel")).not.toBeNull());
  await waitFor(() => expect(screen.getByText(/Tidy/)).toBeTruthy());
});

it("hu154_a_narrow_panel_shows_list_or_detail", async () => {
  await mount();
  await screen.findByRole("list", { name: "Progress" });

  const split = () => document.querySelector(".panel-split");

  expect(split()?.getAttribute("data-showing")).toBe("list");
  fireEvent.click(await trigger("Waiting on you"));
  fireEvent.click(await screen.findByRole("option", { name: /Ship it/ }));
  expect(split()?.getAttribute("data-showing")).toBe("detail");
  fireEvent.click(screen.getByRole("button", { name: "‹ Back" }));
  expect(split()?.getAttribute("data-showing")).toBe("list");
});

it("hu154_other_panels_do_not_change", async () => {
  await mountCentre([extension], { select: extension.id, prepare: app => {
    app.handlers["panel.read"] = () => ({ dir, render: "r1", panel: { root: "root", elements: {
      root: { kind: "stack", children: ["w"] },
      w: { kind: "wait-row", icon: "clock", title: "Plain", children: [] },
    } } });
  } });
  await screen.findByRole("option", { name: /Plain/ });
  expect(document.querySelector(".panel-split")?.hasAttribute("data-folds")).toBe(false);
  expect(document.querySelector(".panel-back")).toBeNull();
});

it("hu229_a_details_disclosure_opens_and_a_branch_chip_copies", async () => {
  const { app } = await mountCentre([extension, agent("a1", "idle", "", { parent: null })], { select: extension.id, prepare: app => {
    app.handlers["panel.read"] = () => ({ dir, render: "r1", panel: { root: "root", elements: {
      root: { kind: "stack", children: ["w1"] },
      w1: { kind: "wait-row", icon: "clock", title: "#7 Ship it", children: ["d"], mark: "now-yours" },
      d: { kind: "details", summary: "Details · 9/10 ui · build/x", children: ["b"] },
      b: { kind: "value-chip", text: "build/x", tone: "text", copy: true },
    } } });
  } });

  await (await screen.findByRole("button", { name: "Details · 9/10 ui · build/x" })).click();
  fireEvent.click(await screen.findByRole("button", { name: "build/x" }));
  await waitFor(() => expect(app.clipboardWrites).toEqual(["build/x"]));
});
