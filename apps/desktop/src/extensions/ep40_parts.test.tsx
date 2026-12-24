import { cleanup, fireEvent, screen, waitFor, within } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import type { RailNode } from "@contracts/agent/RailNode";
import type { CurrentPanel } from "@contracts/extension/CurrentPanel";
import type { Element } from "@contracts/extension/Element";
import { mountCentre } from "../testing/centreFixture";
import { event } from "../testing/nodes";

afterEach(cleanup);

const extension: RailNode = { id: "ext:/queue", name: "queue", parent: null, order: 0, kind: "extension", state: "running", health: null, panel: true };

const row = (key: string, title: string): Element => ({
  kind: "list-row", title, lead: key,
  slots: [{ text: "3", look: { kind: "pill" } }, { text: "Ada Byron", look: { kind: "person", own: false } }, { text: "Agent working", look: { kind: "dot", tone: "pass" } }],
  tick: { on: false, action: { name: "tick", args: { key } } },
  peek: { lead: key, facts: [{ label: "Points", value: "3" }] },
  menu: [{ kind: "action", id: `${key}.go`, label: "Go", key: "Enter", action: { name: "go", args: {} } }, { kind: "action", id: `${key}.add`, label: "Add", key: "S", action: { name: "add", args: {} } }],
});

const marked = (key: string, title: string) => {
  const drawn = row(key, title);

  return drawn.kind === "list-row" ? (drawn.slots ?? []).filter(slot => slot.look?.kind !== "pill").map(slot => slot.text) : [];
};

const listed = (render: string): CurrentPanel => ({
  dir: "/queue", render,
  panel: { root: "root", elements: {
    root: { kind: "stack", children: ["head", "list", "keys"] },
    head: { kind: "header", mark: "Q", title: "Queue", note: "ends today", start: ["view"], end: ["again"] },
    view: { kind: "segments", label: "View", value: "view-list", segments: [{ id: "view-list", label: "List", key: "L", action: { name: "view", args: {} } }, { id: "view-board", label: "Board", key: "B", action: { name: "view", args: {} } }] },
    again: { kind: "button", label: "Refresh", icon: "refresh-cw", key: "R", action: { name: "again", args: {} } },
    list: { kind: "list", label: "Items", children: ["r1", "r2"] },
    r1: row("Q-1", "First"),
    r2: row("Q-2", "Second"),
    keys: { kind: "key-hints", hints: [{ keys: ["B", "L"], label: "board / list" }] },
  } },
});

const mount = async () => {
  let render = 1;
  const { app } = await mountCentre([extension], { select: extension.id, prepare: app => { app.handlers["action.list"] = () => []; app.handlers["panel.read"] = () => listed(`r${render}`); app.handlers["panel.click"] = () => null; } });

  await screen.findByRole("list", { name: "Items" });

  // SAFETY: every recorded `panel.click` names its element.
  const clicked = () => app.calls.filter(call => call.method === "panel.click").map(call => (call.params as { element: string }).element);

  const redraw = async () => {
    const before = document.querySelector(".panel-header");

    render += 1;
    app.emit(event({ name: "panel.changed", data: { dir: "/queue", render: `r${render}` } }));
    await waitFor(() => expect(document.querySelector(".panel-header")).not.toBe(before));
  };

  return { clicked, redraw };
};

const press = (key: string, code = `Key${key.toUpperCase()}`) => fireEvent.keyDown(document.activeElement ?? document.body, { key, code });

const face = (title: string) => screen.getByText(title).closest("button");

it("ep40_a_segment_and_its_key_each_send_one_click", async () => {
  const { clicked, redraw } = await mount();

  fireEvent.click(screen.getByRole("radio", { name: /Board/ }));
  await waitFor(() => expect(clicked()).toEqual(["view-board"]));
  await redraw();

  document.querySelector<HTMLElement>(".extension-panel")?.focus();
  press("l");
  press("b");
  await waitFor(() => expect(clicked()).toEqual(["view-board", "view-board"]));
});

it("ep42_a_tick_box_and_x_send_the_rows_click", async () => {
  const { clicked, redraw } = await mount();

  fireEvent.click(within(screen.getByRole("list", { name: "Items" })).getAllByRole("checkbox")[1] ?? document.body);
  await waitFor(() => expect(clicked()).toEqual(["r2"]));
  await redraw();
  face("First")?.focus();
  press("x");
  await waitFor(() => expect(clicked()).toEqual(["r2", "r1"]));
});

it("ep43_keys_act_on_the_chosen_row_and_still_work_after_a_redraw", async () => {
  const { clicked, redraw } = await mount();

  face("First")?.focus();
  press("ArrowDown", "ArrowDown");
  expect(document.activeElement).toBe(face("Second"));
  press("s");
  await waitFor(() => expect(clicked()).toEqual(["Q-2.add"]));
  await redraw();
  press("Enter", "Enter");
  await waitFor(() => expect(clicked()).toEqual(["Q-2.add", "Q-2.go"]));
  await redraw();
  press("r");
  await waitFor(() => expect(clicked()).toEqual(["Q-2.add", "Q-2.go", "again"]));
});

it("ep44_space_peeks_at_the_chosen_row_and_sends_nothing", async () => {
  const { clicked } = await mount();
  const asides = () => screen.queryAllByRole("complementary").length;
  const before = asides();

  face("First")?.focus();
  press(" ", "Space");
  await within(await screen.findByRole("complementary", { name: "Peek" })).findByText("Q-1");
  press("ArrowDown", "ArrowDown");
  await within(screen.getByRole("complementary", { name: "Peek" })).findByText("Q-2");
  press("Escape", "Escape");
  await waitFor(() => expect(asides()).toBe(before));
  expect(clicked()).toEqual([]);
});

it("ep42_a_slot_drawn_as_a_mark_says_its_text", async () => {
  await mount();

  const marks = within(screen.getAllByRole("listitem")[0] ?? document.body).getAllByRole("img");

  expect(marks.map(mark => mark.getAttribute("aria-label"))).toEqual(marked("Q-1", "First"));
});
