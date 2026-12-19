import { answerQuestion } from "../shelf/bulkQuestionHarness";
import { flush } from "solid-js";
import { cleanup, fireEvent, waitFor } from "@solidjs/testing-library";
import { afterEach, beforeEach, expect, it } from "vitest";
import { event } from "../testing/nodes";
import { bubbleCalls, mountBubbles } from "./bubblesFixture";

beforeEach(() => {
  window.localStorage.clear();
  window.sessionStorage.clear();
});

afterEach(cleanup);

const bubble = (): HTMLElement | null => document.querySelector<HTMLElement>(".bubble:not([hidden])");

const shown = async () => {
  const mounted = await mountBubbles("w", []);

  mounted.setListed([{ ...(await import("../testing/nodes")).info("1", { owner: "w", title: "zsh" }) }]);
  mounted.app.emit(event({ name: "terminal.changed" }));
  await waitFor(() => expect(bubble()).not.toBeNull());
  // ui-sdk binds the Panel's layer in the effect that follows its first render, so a shown Bubble already takes the next press.

  return mounted;
};

it.each([".pane", ".terminal-new", ".rail-row"])("u2307a_an_outside_press_minimises_and_still_reaches_its_target (%s)", async (target) => {
  await shown();

  const outside = document.querySelector<HTMLElement>(target)!;
  let reached = 0;

  outside.addEventListener("pointerdown", () => reached++);
  fireEvent.pointerDown(outside, { button: 0, pointerType: "mouse" });
  flush();
  await waitFor(() => expect(bubble()).toBeNull());
  expect(reached).toBe(1);
  fireEvent.pointerDown(outside, { button: 0, pointerType: "mouse" });
  flush();
  await new Promise((done) => setTimeout(done, 20));
  expect(bubble()).toBeNull();
  expect(reached).toBe(2);
});

it("u2307a_a_press_inside_or_on_its_own_tab_does_not_minimise", async () => {
  await shown();
  fireEvent.pointerDown(bubble()!.querySelector(".bubble-body")!, { button: 0, pointerType: "mouse" });
  flush();
  fireEvent.pointerDown(document.querySelector(".terminal-tab")!, { button: 0, pointerType: "mouse" });
  flush();
  fireEvent.pointerDown(document.body, { button: 2, pointerType: "mouse" });
  flush();
  await new Promise((done) => setTimeout(done, 50));
  expect(bubble()).not.toBeNull();
});

it("u2307a_escape_and_other_keys_still_reach_the_terminal", async () => {
  await shown();

  const escape = new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true });
  const target = bubble()!.querySelector<HTMLElement>(".bubble-body [tabindex]")!;
  let preventedAtTarget: boolean | undefined;

  // ui-sdk's layer stack prevents Escape at the document, after the terminal has had the key; the terminal's turn is the target phase.
  // listener-owner: the terminal field is removed with the mounted App at the end of the test.
  target.addEventListener("keydown", (event) => { preventedAtTarget = event.defaultPrevented; });
  target.dispatchEvent(escape);
  expect(preventedAtTarget).toBe(false);
  expect(bubble()).not.toBeNull();
});

it("u2307a_a_minimised_bubble_keeps_its_place_and_size_and_restores", async () => {
  await shown();

  const style = bubble()!.getAttribute("style");

  fireEvent.pointerDown(document.body, { button: 0, pointerType: "mouse" });
  flush();
  await waitFor(() => expect(bubble()).toBeNull());
  fireEvent.click(document.querySelector(".terminal-tab")!);
  flush();
  await waitFor(() => expect(bubble()).not.toBeNull());
  expect(bubble()!.getAttribute("style")).toBe(style);
});

it("u2307b_the_bubble_is_a_library_layer_and_no_z_index_orders_it", async () => {
  await shown();

  const frame = bubble()!.closest<HTMLElement>(".bubble-frame")!;

  expect(frame.parentElement).toBe(document.body);
  expect(frame.getAttribute("popover")).toBe("manual");
  expect(frame.getAttribute("aria-modal")).not.toBe("true");
  expect(document.querySelector(".centre-stack")!.contains(frame)).toBe(false);

  for (const node of [frame, bubble()!]) expect(node.style.zIndex).toBe("");
});

it("u2307b_the_portal_keeps_the_place_and_the_pane_size", async () => {
  await shown();

  const before = document.querySelector(".pane")!.outerHTML;
  const place = bubble()!.style.cssText;

  fireEvent.pointerDown(document.body, { button: 0, pointerType: "mouse" });
  flush();
  await waitFor(() => expect(bubble()).toBeNull());
  fireEvent.click(document.querySelector(".terminal-tab")!);
  flush();
  await waitFor(() => expect(bubble()).not.toBeNull());
  expect(document.querySelector(".pane")!.outerHTML).toBe(before);
  expect(bubble()!.style.cssText).toBe(place);
});

it("u2307c_the_controls_name_and_call_minimise_maximise_and_close", async () => {
  const mounted = await shown();
  const controls = [...bubble()!.querySelectorAll<HTMLButtonElement>(".bubble-header button")];

  expect(controls.map((button) => button.getAttribute("aria-label"))).toEqual(["Minimise", "Maximise", "Close"]);
  expect(controls.every((button) => button.tagName === "BUTTON" && button.textContent === "")).toBe(true);
  const beforeWidth = bubble()!.style.width;
  fireEvent.click(controls[1]!);
  flush();
  await waitFor(() => expect(bubble()!.style.width).not.toBe(beforeWidth));
  expect(bubble()!.querySelector<HTMLButtonElement>('[aria-label="Restore"]')).not.toBeNull();
  fireEvent.click(bubble()!.querySelector('[aria-label="Restore"]')!);
  flush();
  await waitFor(() => expect(bubble()!.style.width).toBe(beforeWidth));
  fireEvent.click(bubble()!.querySelector('[aria-label="Minimise"]')!);
  flush();
  await waitFor(() => expect(bubble()).toBeNull());
  fireEvent.click(document.querySelector(".terminal-tab")!);
  flush();
  await waitFor(() => expect(bubble()).not.toBeNull());
  fireEvent.click(bubble()!.querySelector('[aria-label="Close"]')!);
  flush();
  await answerQuestion(true);
  await waitFor(() => expect(bubbleCalls(mounted.app, "terminal.close")).toEqual([{ id: "1" }]));
});

it("u2307c_the_bar_keeps_drag_fill_and_keyboard_moves", async () => {
  await shown();

  const header = bubble()!.querySelector<HTMLElement>(".bubble-header")!;
  const before = bubble()!.style.left;

  header.focus();
  fireEvent.keyDown(header, { key: "ArrowRight" });
  flush();
  await waitFor(() => expect(bubble()!.style.left).not.toBe(before));
  fireEvent.dblClick(header);
  flush();
  await waitFor(() => expect(bubble()!.style.width).not.toBe("600px"));
});

it("u2307a_focus_moving_to_a_control_outside_minimises_the_bubble", async () => {
  await shown();

  const inside = bubble()!.querySelector<HTMLElement>(".bubble-body [tabindex]")!;
  const outside = document.body.appendChild(document.createElement("input"));

  inside.focus();
  outside.focus();
  await waitFor(() => expect(bubble()).toBeNull());
});

it("u2307a_focus_landing_outside_an_open_bubble_minimises_it_without_prior_focus_inside", async () => {
  await shown();

  const outside = document.body.appendChild(document.createElement("input"));

  outside.focus();
  await waitFor(() => expect(bubble()).toBeNull());
});

it("u3761_open_bubble_keeps_centre_backdrop_after_bottom_bar_click_until_minimised", async () => {
  await shown();

  const stack = document.querySelector<HTMLElement>(".centre-stack")!;
  const inside = bubble()!.querySelector<HTMLElement>(".bubble-body [tabindex]")!;
  const hintLine = document.querySelector<HTMLElement>(".hint-line")!;
  const tab = document.querySelector<HTMLElement>(".terminal-tab")!;

  inside.focus();
  expect(stack.hasAttribute("data-bubble-open")).toBe(true);

  fireEvent.pointerDown(hintLine, { button: 0, pointerType: "mouse" });
  tab.focus();
  flush();

  expect(bubble()).not.toBeNull();
  expect(document.activeElement?.closest(".bubble")).toBeNull();
  expect(stack.hasAttribute("data-bubble-open")).toBe(true);

  fireEvent.click(tab);
  flush();

  await waitFor(() => expect(bubble()).toBeNull());
  expect(stack.hasAttribute("data-bubble-open")).toBe(false);
});
