import { cleanup, fireEvent, screen, waitFor } from "@solidjs/testing-library";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import type { RailNode } from "@contracts/agent/RailNode";
import type { CurrentPanel } from "@contracts/extension/CurrentPanel";
import type { Element } from "@contracts/extension/Element";
import { mountCentre } from "../testing/centreFixture";
import { agent, event } from "../testing/nodes";
import { foldMotion, type FoldEngine } from "../ui/fold";

afterEach(cleanup);

let seen = 0;

let dir = "/hu216-0";

let extension: RailNode;

let hum: boolean | null = null;

beforeEach(() => {
  seen += 1;
  hum = null;
  dir = `/hu216-${seen}`;
  extension = { id: `ext:${dir}`, name: "hum", parent: null, order: 0, kind: "extension", state: "running", health: null, panel: true };
});

const elements = () => ({
  root: { kind: "split", left: ["types"], right: ["path"] },
  types: { kind: "text", text: "Types of work" },
  path: { kind: "path", steps: [
    { mark: "skipped", name: "Draft", id: "draft", children: ["why"], open: hum },
    { mark: "added", name: "Check", id: "check", children: ["why"], show: "always", button: { label: "Skip", action: { name: "skip", args: {} }, after: "note" }, note: "added" },
    { mark: "at-fault", name: "Build", file: { text: "plan.md", path: "/repo/plan.md" }, link: { text: "PR 9", url: "https://github.com/saadshahd/roundup/pull/9" }, at: { kind: "now" }, note: "failed", button: { label: "Re-run", action: { name: "rerun", args: {} }, after: "text" } },
  ] },
  why: { kind: "text", text: "Because" },
} satisfies Record<string, Element>);

const shown = (render: string): CurrentPanel => ({ dir, render, panel: { root: "root", elements: elements() } });

const mount = () => mountCentre([extension, agent("a1", "idle", "", { parent: null })], { select: extension.id, prepare: app => {
  app.handlers["panel.read"] = () => shown("r1");
  app.handlers["panel.click"] = () => null;
} });

it("hu216_split_shows_two_sides", async () => {
  await mount();

  await screen.findByRole("list", { name: "Progress" });
  expect(document.querySelectorAll(".panel-split > .panel-list, .panel-split > .panel-detail")).toHaveLength(2);
});

it("hu216_a_narrow_split_shows_one_side_with_a_way_back", async () => {
  await mount();
  await screen.findByText("Types of work");

  const split = () => document.querySelector(".panel-split");

  expect(split()?.getAttribute("data-showing")).toBe("list");
  fireEvent.click(screen.getByText("Types of work"));
  expect(split()?.getAttribute("data-showing")).toBe("detail");
  fireEvent.click(screen.getByRole("button", { name: /Back/ }));
  expect(split()?.getAttribute("data-showing")).toBe("list");
});

it("hu216_a_step_holds_elements_and_opens_in_place", async () => {
  const animateLayout = vi.fn<FoldEngine["animateLayout"]>((_scope, update) => update().then(() => ({ finished: Promise.resolve() })));
  const animate = vi.fn<FoldEngine["animate"]>();
  const stop = foldMotion(document, () => false, { animateLayout, animate });

  try {
    await mount();

    const step = await screen.findByRole("button", { name: "Draft" });

    expect(document.querySelectorAll(".panel-path-press")).toHaveLength(1);
    expect(step.getAttribute("aria-expanded")).toBe("false");
    expect(document.querySelectorAll(".panel-path-under")).toHaveLength(1);
    fireEvent.click(step, { detail: 1 });
    expect(animateLayout).toHaveBeenCalledOnce();
    expect(step.getAttribute("aria-expanded")).toBe("true");
    expect(document.querySelectorAll(".panel-path-under")).toHaveLength(2);
  } finally {
    stop();
  }
});

it("hu216_a_press_and_hum_the_last_holds", async () => {
  const { app } = await mount();

  const step = await screen.findByRole("button", { name: "Draft" });

  fireEvent.click(step);
  expect(step.getAttribute("aria-expanded")).toBe("true");
  hum = false;
  app.handlers["panel.read"] = () => shown("r2");
  app.emit(event({ name: "panel.changed", data: { dir, render: "r2" } }));
  await waitFor(() => expect(screen.getByRole("button", { name: "Draft" }).getAttribute("aria-expanded")).toBe("false"));
  fireEvent.click(screen.getByRole("button", { name: "Draft" }));
  expect(screen.getByRole("button", { name: "Draft" }).getAttribute("aria-expanded")).toBe("true");
});

it("hu216_a_step_button_positions", async () => {
  const { app } = await mount();

  const skip = await screen.findByRole("button", { name: "Skip" });
  const rerun = screen.getByRole("button", { name: "Re-run" });

  expect(skip.previousElementSibling?.className).toContain("panel-meta");
  expect(rerun.previousElementSibling?.className).toContain("panel-meta");
  fireEvent.click(skip);
  await waitFor(() => expect(app.calls.find(call => call.method === "panel.click")).toMatchObject({ params: { element: expect.stringMatching(/#1$/) } }));
});

it("hu216_the_new_marks_have_reader_text", async () => {
  await mount();
  await screen.findByRole("list", { name: "Progress" });

  for (const text of ["Skipped", "Added", "At fault"]) expect(screen.getAllByRole("img", { name: text }).length).toBeGreaterThan(0);
});

it("hu216_a_file_link_opens_as_the_app_opens_files", async () => {
  const { app } = await mount();

  fireEvent.click(await screen.findByRole("button", { name: "plan.md" }));
  expect(app.editorOpened).toEqual(["/repo/plan.md"]);
});
