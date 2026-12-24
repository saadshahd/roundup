import { cleanup, fireEvent, screen, waitFor, within } from "@solidjs/testing-library";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { flush } from "solid-js";
import type { RailNode } from "@contracts/agent/RailNode";
import type { CurrentPanel } from "@contracts/extension/CurrentPanel";
import type { MenuItem } from "@contracts/extension_board/MenuItem";
import type { Element as PanelElement } from "@contracts/extension/Element";
import { mountCentre } from "../testing/centreFixture";
import { event } from "../testing/nodes";

const extension: RailNode = { id: "ext:/hum", name: "hum", parent: null, order: 0, kind: "extension", state: "running", health: null, panel: true };

const frame = () => new Promise(resolve => requestAnimationFrame(resolve));

const settle = async () => { await frame(); await frame(); await new Promise(resolve => setTimeout(resolve, 0)); };

const panelAt = (render: string, options: { drop?: boolean; todo?: string[]; done?: string[] } = {}): CurrentPanel => {
  const todo = options.todo ?? ["c1", "c2"];
  const done = options.done ?? ["c3"];

  const columns = [
    { id: "todo", title: "Todo", glyph: null, cards: todo },
    { id: "done", title: "Done", glyph: null, cards: done },
  ];

  const cols: PanelElement = options.drop === false ? { kind: "columns", columns } : { kind: "columns", drop: { name: "drop", args: { keep: "me" } }, columns };

  const open: MenuItem = { kind: "action", id: "open", label: "Open", action: { name: "open-card", args: {} } };

  const cards = Object.fromEntries([...todo, ...done].map((id): [string, PanelElement] => [id, { kind: "card", title: `Card ${id}`, slots: [], menu: id === "c1" ? [open] : null }]));

  return { dir: "/hum", render, panel: { root: "root", elements: { ...cards, root: { kind: "stack", children: ["cols"] }, cols } } };
};

const holds = (column: string, id: string) => within(screen.getByRole("region", { name: column })).queryByText(`Card ${id}`) !== null;

const clicks = (app: { calls: readonly { method: string; params?: unknown }[] }) => app.calls.filter(call => call.method === "panel.click");

const calls = (app: { calls: readonly { method: string }[] }) => app.calls.length;

let hover: string | null = null;

let at = 0;

const place = (element: Element) => {
  const section = element.closest<HTMLElement>(".panel-column");
  const left = section?.getAttribute("aria-label") === "Done" ? 200 : 0;

  return { x: left, y: 0, left, top: 0, right: left + 200, bottom: 600, width: 200, height: 600, toJSON() {} };
};

beforeEach(() => {
  hover = null;
  vi.stubGlobal("matchMedia", () => ({ matches: false, addEventListener() {}, removeEventListener() {} }));
  vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockImplementation(function (this: HTMLElement) {
    if (this.classList.contains("panel-column")) return place(this);
    const inside = this.closest(".panel-column");

    if (!inside) return { x: 0, y: 0, left: 0, top: 0, right: 800, bottom: 600, width: 800, height: 600, toJSON() {} };

    const left = this.hasAttribute("data-dnd-dragging") ? at : inside?.getAttribute("aria-label") === "Done" ? 200 : 0;

    return { x: left, y: 0, left, top: 0, right: left + 200, bottom: 20, width: 200, height: 20, toJSON() {} };
  });
  Object.defineProperty(document, "elementFromPoint", { configurable: true, value: () => hover === null ? document.body : screen.getByRole("region", { name: hover }) });
  Object.defineProperty(document.body, "setPointerCapture", { configurable: true, writable: true, value: () => {} });
  Object.defineProperty(document, "getAnimations", { configurable: true, value: () => [] });
  Object.defineProperty(HTMLElement.prototype, "getAnimations", { configurable: true, value: () => [] });
});

afterEach(() => { cleanup(); vi.restoreAllMocks(); vi.unstubAllGlobals(); });

const mount = (current: () => CurrentPanel, answer: () => Promise<never> | null = () => null) => mountCentre([extension], { select: extension.id, prepare: app => { app.handlers["panel.read"] = current; app.handlers["panel.click"] = answer; } });

const pointer = (type: string, target: EventTarget, x: number, y = 10) => {
  at = x;
  target.dispatchEvent(new PointerEvent(type, { isPrimary: true, pointerId: 1, pointerType: "mouse", button: 0, buttons: type === "pointerup" ? 0 : 1, clientX: x, clientY: y, bubbles: true, cancelable: true }));
  flush();
};

const lift = async (id: string, over: string | null) => {
  const card = (await screen.findByText(`Card ${id}`)).closest<HTMLElement>(".panel-card") ?? document.body;

  hover = null;
  pointer("pointerdown", card, 10);
  pointer("pointermove", document, 40); await settle();
  hover = over;

  for (const step of [1, 2, 3]) {
    pointer("pointermove", document, (over === "Done" ? 300 : over === "Todo" ? 50 : 900) + step); await settle();
    await new Promise(resolve => setTimeout(resolve, 60));
  }

  return card;
};

const drop = async (id: string, over: string | null) => {
  await lift(id, over);
  pointer("pointerup", document, over === "Done" ? 300 : 900); await settle();
};

it("u8087_no_drop_action_means_no_drag", async () => {
  const { app } = await mount(() => panelAt("r1", { drop: false }));

  await drop("c1", "Done");

  expect(clicks(app)).toHaveLength(0);
  expect(document.querySelector("[data-dnd-dragging]")).toBeNull();
  expect(holds("Todo", "c1")).toBe(true);
});

it("u8087_a_drop_on_another_column_sends_one_click", async () => {
  const { app } = await mount(() => panelAt("r1"));

  await drop("c1", "Done");

  await waitFor(() => expect(clicks(app)).toHaveLength(1));
  expect(clicks(app)[0]?.params).toEqual({ render: "r1", element: "cols", inputs: { card: "c1", column: "done" } });
});

it("u8087_a_drop_on_its_own_column_or_esc_sends_nothing", async () => {
  const { app } = await mount(() => panelAt("r1"));

  await drop("c1", "Todo");
  await drop("c2", null);
  expect(clicks(app)).toHaveLength(0);

  await lift("c1", "Done");
  fireEvent.keyDown(document.body, { key: "Escape", code: "Escape" });
  pointer("pointerup", document, 300); await settle();

  expect(clicks(app)).toHaveLength(0);
  expect(holds("Todo", "c1")).toBe(true);
});

it("u8087_dragging_calls_nothing_before_the_drop", async () => {
  const { app } = await mount(() => panelAt("r1"));

  await screen.findByText("Card c1");

  const before = calls(app);

  await lift("c1", "Done");

  expect(calls(app)).toBe(before);
  pointer("pointerup", document, 300); await settle();
});

it("u8087_the_card_stays_where_dropped_until_the_render_answers", async () => {
  const { app } = await mount(() => panelAt("r1"), () => new Promise(() => {}));

  await drop("c1", "Done");

  await waitFor(() => expect(clicks(app)).toHaveLength(1));
  expect(holds("Done", "c1")).toBe(true);
  expect(holds("Todo", "c1")).toBe(false);
});

it("u8087_a_render_that_keeps_the_card_puts_it_back", async () => {
  let current = panelAt("r1");
  const { app } = await mount(() => current);

  await drop("c1", "Done");
  await waitFor(() => expect(holds("Done", "c1")).toBe(true));

  current = panelAt("r2");
  app.emit(event({ name: "panel.changed", data: { dir: "/hum", render: "r2" } }));

  await waitFor(() => expect(holds("Todo", "c1")).toBe(true));
  expect(holds("Done", "c1")).toBe(false);
});

it("u8087_reduced_motion_drops_the_drag_animation", async () => {
  const animate = vi.fn(() => ({ finished: Promise.resolve(), cancel() {}, finish() {}, addEventListener() {}, removeEventListener() {} }));

  Object.defineProperty(HTMLElement.prototype, "animate", { configurable: true, value: animate });
  vi.stubGlobal("matchMedia", () => ({ matches: true, addEventListener() {}, removeEventListener() {} }));
  await mount(() => panelAt("r1"));

  await drop("c1", "Done");

  expect(animate).not.toHaveBeenCalled();
  vi.unstubAllGlobals();
});

it("u8087_the_menu_still_works_without_a_drag", async () => {
  const { app } = await mount(() => panelAt("r1"));

  fireEvent.contextMenu(await screen.findByText("Card c1"));
  fireEvent.click(await screen.findByRole("menuitem", { name: "Open" }));

  await waitFor(() => expect(clicks(app)).toHaveLength(1));
  expect(clicks(app)[0]?.params).toEqual({ render: "r1", element: "open", inputs: {} });
});

it("u8087_a_drag_over_200_cards_re_renders_no_card", async () => {
  const many = Array.from({ length: 200 }, (_, index) => `x${index}`);

  await mount(() => panelAt("r1", { todo: many, done: [] }));
  await screen.findByText("Card x0");

  const cards = [...document.querySelectorAll(".panel-card")];
  const watcher = new MutationObserver(() => {});

  watcher.observe((document.querySelector(".panel-columns") ?? document.body), { subtree: true, childList: true, attributes: true, characterData: true, attributeFilter: ["class", "aria-label"] });
  await lift("x0", "Done");
  pointer("pointermove", document, 320); await settle();
  pointer("pointermove", document, 340); await settle();

  const touched = watcher.takeRecords().filter(record => record.type === "childList" || (record.target instanceof Element && record.target.classList.contains("panel-card") && record.target.getAttribute("data-dnd-dragging") === null && record.attributeName === "aria-label"));

  watcher.disconnect();
  pointer("pointerup", document, 300); await settle();

  expect(touched).toHaveLength(0);
  expect(cards.slice(1).every(card => card.isConnected)).toBe(true);
});

it("ep39_a_drop_under_a_short_column_counts_for_that_column", async () => {
  const { app } = await mount(() => panelAt("r1", { todo: ["c1", "c2", "c4", "c5", "c6"], done: ["c3"] }));

  await lift("c1", "Done");
  pointer("pointerup", document, 300, 580); await settle();

  await waitFor(() => expect(clicks(app)).toHaveLength(1));
  expect(clicks(app)[0]?.params).toEqual({ render: "r1", element: "cols", inputs: { card: "c1", column: "done" } });
});

it("ep39_a_drop_in_the_own_lane_sends_nothing", async () => {
  const { app } = await mount(() => panelAt("r1", { todo: ["c1", "c2", "c4", "c5", "c6"], done: ["c3"] }));

  await lift("c3", "Done");
  pointer("pointerup", document, 300, 580); await settle();

  expect(clicks(app)).toHaveLength(0);
  expect(holds("Done", "c3")).toBe(true);
});

it("ep39_the_menu_and_drops_on_cards_are_unchanged", async () => {
  const first = await mount(() => panelAt("r1"));

  await drop("c2", "Done");

  await waitFor(() => expect(clicks(first.app)).toHaveLength(1));
  expect(clicks(first.app)[0]?.params).toEqual({ render: "r1", element: "cols", inputs: { card: "c2", column: "done" } });

  cleanup();

  const second = await mount(() => panelAt("r1"));

  fireEvent.contextMenu(await screen.findByText("Card c1"));
  fireEvent.click(await screen.findByRole("menuitem", { name: "Open" }));

  await waitFor(() => expect(clicks(second.app)).toHaveLength(1));
  expect(clicks(second.app)[0]?.params).toEqual({ render: "r1", element: "open", inputs: {} });
});
