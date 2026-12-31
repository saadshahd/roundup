import { cleanup, fireEvent, screen, waitFor } from "@solidjs/testing-library";
import { flush } from "solid-js";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { RpcError } from "../app/seam";
import { agent, workstream } from "../testing/nodes";
import { mountTodos, todo, todoCallsTo as callsTo, todoEvent } from "./testHarness";

const by = (id: string) => ({ kind: "agent" as const, id, parent: null });

const RAIL = [workstream("w", { name: "work" }), agent("a", "idle", "", { name: "alpha" }), agent("b", "idle", "", { name: "beta", order: 1 })];

const box = (left: number, top: number, width: number, height: number) => ({ x: left, y: top, left, top, width, height, right: left + width, bottom: top + height, toJSON() {} });

const at = { a: { x: 100, y: 410 }, b: { x: 100, y: 470 }, w: { x: 100, y: 350 }, empty: { x: 100, y: 900 }, outside: { x: 700, y: 410 } };

const tick = () => new Promise(resolve => requestAnimationFrame(resolve));

const pointer = (type: string, target: EventTarget, x: number, y: number) => {
  target.dispatchEvent(new PointerEvent(type, { isPrimary: true, pointerId: 1, pointerType: "mouse", button: 0, buttons: type === "pointerup" ? 0 : 1, clientX: x, clientY: y, bubbles: true, cancelable: true }));
  flush();
};

beforeEach(() => {
  vi.stubGlobal("matchMedia", () => ({ matches: true, addEventListener() {}, removeEventListener() {} }));
  Object.defineProperty(document.body, "setPointerCapture", { configurable: true, writable: true, value: () => {} });
  Object.defineProperty(document, "getAnimations", { configurable: true, value: () => [] });
  Object.defineProperty(HTMLElement.prototype, "getAnimations", { configurable: true, value: () => [] });
  vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockImplementation(function (this: HTMLElement) {
    const rowId = this.matches(".rail-row[data-id]") ? this.dataset.id : undefined;

    if (rowId) return box(0, { w: 350, a: 410, b: 470 }[rowId] ?? 600, 300, 50);

    if (this.matches("section.rail")) return box(0, 300, 300, 400);

    if (this.matches(".todo-row-button, [data-todo], [data-id]")) return box(500, 100, 300, 40);

    return box(0, 0, 1000, 1000);
  });
});

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

const lift = async (to: { x: number; y: number }) => {
  const row = await screen.findByRole("button", { name: "Idle #1 todo 1" });

  Object.defineProperty(document, "elementFromPoint", { configurable: true, value: () => document.querySelector(".rail-row[data-id]") });
  pointer("pointerdown", row, 600, 120);
  await tick();
  pointer("pointermove", document, 600, 130);
  await tick();
  pointer("pointermove", document, to.x, to.y);
  await tick();
  await tick();

  return row;
};

const release = async (to: { x: number; y: number }) => {
  pointer("pointerup", document, to.x, to.y);
  await tick();
  await tick();
};

const railRow = (id: string) => document.querySelector<HTMLElement>(`.rail-row[data-id="${id}"]`) ?? document.body;

it("tl4_a_drop_on_a_rail_agent_assigns_once", async () => {
  const { app } = await mountTodos([todo(1)], true, RAIL, true);
  const who = () => document.querySelector(".todo-row[data-todo=\"1\"] .todo-line-who")?.textContent ?? null;

  const before = who();

  await lift(at.a);
  await waitFor(() => expect(railRow("a").hasAttribute("data-todo-drop")).toBe(true));
  expect(railRow("b").hasAttribute("data-todo-drop")).toBe(false);
  await release(at.a);
  await waitFor(() => expect(callsTo(app, "todo.assign").map(call => call.params)).toEqual([{ id: 1, owner: by("a") }]));
  expect(callsTo(app, "todo.move")).toEqual([]);
  expect(callsTo(app, "todo.reorder")).toEqual([]);
  expect(railRow("a").hasAttribute("data-todo-drop")).toBe(false);
  expect(who()).toBe(before);

  app.emit(todoEvent("todo.updated", todo(1, { owner: by("a"), revision: 2 })));
  await waitFor(() => expect(who()).not.toBe(before));
});

it("tl4_own_agent_or_empty_space_calls_nothing", async () => {
  const { app } = await mountTodos([todo(1, { owner: by("a") })], true, RAIL, true);

  for (const to of [at.a, at.empty, at.outside]) {
    await lift(to);
    expect(document.querySelector("[data-todo-drop]")).toBeNull();
    await release(to);
  }

  await lift(at.b);
  await waitFor(() => expect(railRow("b").hasAttribute("data-todo-drop")).toBe(true));
  fireEvent.keyDown(document.body, { key: "Escape", code: "Escape" });
  await tick();
  await tick();
  await release(at.b);

  expect(callsTo(app, "todo.assign")).toEqual([]);
  expect(callsTo(app, "todo.move")).toEqual([]);
  expect(callsTo(app, "todo.reorder")).toEqual([]);
  await waitFor(() => expect(document.querySelector('.todo-row[data-todo="1"]')).not.toBeNull());
});

it("tl4_a_workstream_drop_still_moves", async () => {
  const { app } = await mountTodos([todo(1)], true, RAIL, true);

  await lift(at.w);
  await release(at.w);
  await waitFor(() => expect(callsTo(app, "todo.move").map(call => call.params)).toEqual([{ id: 1, home: "w" }]));
  expect(callsTo(app, "todo.assign")).toEqual([]);
});

it("u362_a_failed_move_shows_the_message", async () => {
  const { app } = await mountTodos([todo(1)], true, RAIL, true);
  const refusal = new RpcError(-32003, "Cannot move this Todo");

  app.handlers["todo.move"] = () => { throw refusal; };

  const row = await lift(at.w);

  await release(at.w);
  await waitFor(() => expect(callsTo(app, "todo.move").map(call => call.params)).toEqual([{ id: 1, home: "w" }]));
  expect(await screen.findByRole("alert", { name: refusal.message })).toBeTruthy();
  expect(row.isConnected).toBe(true);
});

it("tl4_a_refused_assign_keeps_the_row", async () => {
  const { app } = await mountTodos([todo(1)], true, RAIL, true);
  const refusal = new RpcError(-32003, "Agent unavailable; choose another owner");

  app.handlers["todo.assign"] = () => { throw refusal; };

  const row = await lift(at.a);

  await release(at.a);
  await waitFor(() => expect(callsTo(app, "todo.assign")).toHaveLength(1));
  expect(await screen.findByRole("alert", { name: refusal.message })).toBeTruthy();
  expect(row.isConnected).toBe(true);
});
