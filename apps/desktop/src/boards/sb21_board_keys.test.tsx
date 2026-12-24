import { cleanup, waitFor } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import { mountApp, select } from "../testing/appFixture";
import { centre, installFakeExcalidraw, uninstallFakeExcalidraw, waitForOpen } from "./boardsFixture";
import { closeBoard } from "./open";

afterEach(() => {
  closeBoard();
  cleanup();
  uninstallFakeExcalidraw();
});

const press = (target: Element, key: string, init: KeyboardEventInit = {}) => {
  const event = new KeyboardEvent("keydown", { key, code: key.length === 1 ? `Key${key.toUpperCase()}` : key, bubbles: true, cancelable: true, ...init });

  target.dispatchEvent(event);

  return event;
};

const openBoard = async () => {
  await mountApp((app) => {
    Object.assign(app.handlers, {
      "board.read": () => ({ items: [], revision: 1 }),
      "board.edit": () => ({ revision: 2 }),
      "board.presence": () => null,
      "board.readPresence": () => ({ actors: [] }),
      "board.readLibrary": () => ({ libraryItems: [] }),
    });
  });
  installFakeExcalidraw();
  select("harbor");
  press(document.activeElement ?? document.body, "s", { metaKey: true });
  await waitForOpen();

  const canvas = document.querySelector<HTMLElement>("[data-excalidraw-canvas]");

  if (canvas == null) throw new Error("expected the canvas");

  canvas.tabIndex = -1;

  return canvas;
};

it.each([
  ["⌘Z", { metaKey: true }],
  ["⇧⌘Z", { metaKey: true, shiftKey: true }],
])("sb21_%s_reaches_the_focused_canvas", async (_keys, init) => {
  const canvas = await openBoard();
  const reached: string[] = [];

  canvas.onkeydown = (event) => reached.push(event.key);
  canvas.focus();
  press(canvas, "z", init);

  expect(reached).toEqual(["z"]);
});

it("sb21_opening_by_key_puts_focus_on_the_board", async () => {
  await openBoard();
  await waitFor(() => expect(centre()?.contains(document.activeElement)).toBe(true));
});

it("sb21_cmd_s_closes_an_open_board", async () => {
  const canvas = await openBoard();

  canvas.focus();
  press(canvas, "s", { metaKey: true });
  await waitFor(() => expect(centre() === null).toBe(true));
});

it("sb21_esc_with_nothing_left_to_end_closes_the_board", async () => {
  const canvas = await openBoard();

  canvas.focus();
  press(canvas, "Escape");
  await waitFor(() => expect(centre() === null).toBe(true));
});
