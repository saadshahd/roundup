import { cleanup, waitFor } from "@solidjs/testing-library";
import { createRoot, flush } from "solid-js";
import { afterEach, beforeEach, expect, it } from "vitest";
import { registerKeys } from "../keys/registry";
import { bubbleCalls, bubbleChord, mountBubbles } from "./bubblesFixture";

beforeEach(() => { window.sessionStorage.clear(); window.localStorage.clear(); });

afterEach(cleanup);

it("u501_shortcuts_follow_focus", async () => {
  const { app } = await mountBubbles();

  const panel = document.body.appendChild(document.createElement("div"));
  let open = true;
  const pressed: string[] = [];

  const dispose = createRoot((stop) => {
    registerKeys({ kind: "layer", element: () => panel, active: () => open, modal: true }, [{ chords: ["Meta+KeyT"], run: () => pressed.push("layer") }]);

    return stop;
  });

  bubbleChord("t");
  expect([pressed, bubbleCalls(app, "terminal.open")]).toEqual([["layer"], []]);

  open = false;
  bubbleChord("t");
  expect(pressed).toEqual(["layer"]);
  await waitFor(() => expect(bubbleCalls(app, "terminal.open")).toHaveLength(1));

  dispose();
  panel.remove();
});

it("u501_disposal_leaves_no_stale_bubble_callback", async () => {
  const { app } = await mountBubbles();
  cleanup();

  const event = bubbleChord("t");

  expect(event.defaultPrevented).toBe(false);
  expect(bubbleCalls(app, "terminal.open")).toEqual([]);
});
