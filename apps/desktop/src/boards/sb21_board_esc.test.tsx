import { cleanup, waitFor } from "@solidjs/testing-library";
import { afterEach, expect, it, vi } from "vitest";
import { closeBoard } from "./open";
import { USER_ACTOR, centre, item, openWith, press, rectElement, sessionOf, type BoardFixture } from "./boardsFixture";
import { copy } from "./copy";

afterEach(() => {
  vi.restoreAllMocks();
  closeBoard();
  cleanup();
});

const need = <T,>(value: T | null | undefined): T => {
  if (value == null) throw new Error("expected a value");

  return value;
};

const keyDown = (target: Element, key: string, init: KeyboardEventInit = {}) => {
  const event = new KeyboardEvent("keydown", { key, code: key.length === 1 ? `Key${key.toUpperCase()}` : key, bubbles: true, cancelable: true, ...init });

  target.dispatchEvent(event);

  return event;
};

const open = async () => {
  const fixture = await openWith([item("a", 0)]);
  const canvas = need(document.querySelector<HTMLElement>("[data-excalidraw-canvas]"));

  canvas.focus();

  return { fixture, canvas };
};

const still = async (fixture: BoardFixture) => {
  await new Promise<void>((resolve) => setTimeout(resolve, 30));
  expect(centre()).not.toBeNull();
  expect(fixture.excalidraw.elements()).toHaveLength(1);
};

it.each([
  ["a text edit", { editingTextElement: {} }],
  ["a line in progress", { multiElement: {}, newElement: {} }],
  ["a drawing tool", { activeTool: { type: "rectangle" } }],
  ["the eraser", { activeTool: { type: "eraser" } }],
  ["a menu", { openMenu: "canvas" }],
  ["a popup", { openPopup: "strokeColorPicker" }],
  ["a dialog", { openDialog: { name: "help" } }],
  ["a context menu", { contextMenu: {} }],
])("sb21_esc_ends_one_thing_per_press_%s", async (_name, state) => {
  const { fixture, canvas } = await open();
  const reached: string[] = [];

  canvas.onkeydown = (event) => reached.push(event.key);
  fixture.excalidraw.emitChange(fixture.excalidraw.elements(), { ...state, selectedElementIds: { a: true } });
  keyDown(canvas, "Escape");
  expect(reached).toEqual(["Escape"]);
  await still(fixture);
});

it("sb21_esc_ends_one_thing_per_press_a_selected_shape", async () => {
  const { fixture, canvas } = await open();
  const reached: string[] = [];

  canvas.onkeydown = (event) => reached.push(event.key);
  fixture.excalidraw.emitChange(fixture.excalidraw.elements(), { selectedElementIds: { a: true } });
  keyDown(canvas, "Escape");
  expect(reached).toEqual([]);
  expect(fixture.excalidraw.state().selectedElementIds).toEqual({});
  expect(fixture.excalidraw.captures.at(-1)).toBe("NEVER");
  await still(fixture);

  keyDown(canvas, "Escape");
  await waitFor(() => expect(centre() === null).toBe(true));
});

it("sb21_esc_ends_one_thing_per_press_the_library_panel", async () => {
  const { fixture, canvas } = await open();

  fixture.excalidraw.emitChange(fixture.excalidraw.elements(), { openSidebar: { name: "default" } });
  keyDown(canvas, "Escape");
  expect(fixture.excalidraw.closedSidebars).toBe(1);
  await still(fixture);
});

it("sb21_esc_ends_one_thing_per_press_pointer_down", async () => {
  const { fixture, canvas } = await open();

  fixture.excalidraw.emitPointer("down");
  keyDown(canvas, "Escape");
  await still(fixture);
});

it("sb21_a_held_esc_never_closes_the_board", async () => {
  const { fixture, canvas } = await open();

  keyDown(canvas, "Escape", { repeat: true });
  await still(fixture);
});

it("sb21_the_note_editor_esc_only_drops_its_note", async () => {
  const { fixture } = await open();

  fixture.excalidraw.emitChange(fixture.excalidraw.elements(), { selectedElementIds: { a: true } });
  await waitFor(() => expect(document.querySelector(`button[aria-label="${copy.note}"]`)).not.toBeNull());
  press(copy.note);

  const field = await waitFor(() => {
    const found = document.querySelector<HTMLTextAreaElement>(".note-editor textarea");

    expect(found).not.toBeNull();

    return need(found);
  });

  keyDown(field, "Escape");
  await waitFor(() => expect(document.querySelector(".note-editor")).toBeNull());
  expect(centre()).not.toBeNull();
});

it("sb21_focus_returns_to_the_canvas_after_the_note_editor_closes", async () => {
  const { fixture } = await open();

  fixture.excalidraw.emitChange(fixture.excalidraw.elements(), { selectedElementIds: { a: true } });
  await waitFor(() => expect(document.querySelector(`button[aria-label="${copy.note}"]`)).not.toBeNull());
  press(copy.note);

  const field = await waitFor(() => need(document.querySelector<HTMLTextAreaElement>(".note-editor textarea")));

  keyDown(field, "Escape");
  await waitFor(() => expect(document.querySelector(".note-editor")).toBeNull());
  await waitFor(() => expect(document.activeElement).toBe(document.querySelector("[data-excalidraw-canvas]")));
});

it.each([
  ["⌃Z", false, { ctrlKey: true }],
  ["⇧⌃Z", true, { ctrlKey: true, shiftKey: true }],
])("sb21_⌃Z_and_⇧⌃Z_undo_and_redo_on_the_canvas_%s", async (_name, shift, init) => {
  vi.spyOn(navigator, "platform", "get").mockReturnValue("MacIntel");

  const { canvas } = await open();
  const reached: { meta: boolean; ctrl: boolean; shift: boolean }[] = [];

  canvas.onkeydown = (event) => reached.push({ meta: event.metaKey, ctrl: event.ctrlKey, shift: event.shiftKey });
  keyDown(canvas, "z", init);
  expect(reached).toEqual([{ meta: true, ctrl: false, shift }]);
});

it("sb21_cmd_s_in_mid_text_keeps_the_text", async () => {
  const { fixture, canvas } = await open();
  const field = document.createElement("textarea");
  let blurred = false;

  canvas.append(field);

  field.onblur = () => {
    blurred = true;
  };

  field.focus();
  fixture.excalidraw.emitChange([...fixture.excalidraw.elements(), rectElement("typed", 200)], { editingTextElement: {} });
  expect(fixture.board.edits).toEqual([]);
  keyDown(field, "s", { metaKey: true });
  await waitFor(() => expect(centre() === null).toBe(true));
  expect(blurred).toBe(true);
  await waitFor(() => expect(fixture.board.edits.flatMap((edit) => edit.ops).map((op) => op.op)).toContain("add"));
});

it("sb21_cmd_s_with_a_line_in_progress_keeps_the_line", async () => {
  const { fixture, canvas } = await open();
  const reached: string[] = [];

  canvas.onkeydown = (event) => reached.push(event.key);
  fixture.excalidraw.emitChange([...fixture.excalidraw.elements(), rectElement("line", 200)], { multiElement: {}, newElement: {} });
  keyDown(canvas, "s", { metaKey: true });
  await waitFor(() => expect(centre() === null).toBe(true));
  expect(reached).toContain("Escape");
  await waitFor(() => expect(fixture.board.edits.flatMap((edit) => edit.ops).map((op) => op.op)).toContain("add"));
});

it("sb21_an_agent_shape_survives_the_users_undo", async () => {
  const { fixture } = await open();

  sessionOf(fixture.connected);
  fixture.excalidraw.captures.length = 0;
  fixture.board.items.push(item("agent", 300, { kind: "agent", id: "agy", parent: "home" }));
  fixture.app.emit({ actor: USER_ACTOR, name: "board.changed", data: { home: "home" } });
  await waitFor(() => expect(fixture.excalidraw.elements()).toHaveLength(2));
  expect(fixture.excalidraw.captures.length).toBeGreaterThan(0);
  expect(fixture.excalidraw.captures.every((capture) => capture === "NEVER")).toBe(true);
});

it("sb21_closing_returns_focus_to_where_it_was", async () => {
  const before = document.createElement("button");

  document.body.append(before);
  before.focus();

  const { fixture } = await open();

  fixture.excalidraw.elements();
  await waitFor(() => expect(centre()?.contains(document.activeElement)).toBe(true));
  keyDown(need(document.activeElement), "s", { metaKey: true });
  await waitFor(() => expect(centre() === null).toBe(true));
  await waitFor(() => expect(document.activeElement).toBe(before));
  before.remove();
});
