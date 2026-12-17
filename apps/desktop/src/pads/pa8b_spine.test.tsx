import { cleanup, fireEvent, screen, waitFor } from "@solidjs/testing-library";
import { afterEach, expect, it, vi } from "vitest";
import type { Pad } from "@contracts/pad/Pad";
import { AGENT, openShelf, padOf, padShown } from "./padsFixture";

afterEach(() => { cleanup(); vi.restoreAllMocks(); });

const centre = () => document.querySelector<HTMLElement>('.pad-centre[data-open="true"]');

const spine = () => document.querySelector<HTMLElement>(".pad-spine");

const must = <Found,>(found: Found | null | undefined): Found => {
  if (found === null || found === undefined) throw new Error("missing element");

  return found;
};

const frame = () => must(document.querySelector<HTMLElement>(".pad-frame"));

const pull = () => Number(frame().style.getPropertyValue("--pull"));

const WIDTH = 1000;

const SPINE = 24;

const EXTENT = WIDTH - SPINE;

const openPad = async () => {
  const pad: Pad = { ...padOf("plan", AGENT), need: { kind: "pick", why: "choose one", by: AGENT, at: 1 } };
  const shelf = await openShelf([pad], false, false, "/p", { search: false });

  fireEvent.click(must(document.querySelector<HTMLElement>("[data-pad-need]")));
  await padShown();
  Object.defineProperty(frame(), "clientWidth", { configurable: true, value: WIDTH });
  Object.defineProperty(must(spine()), "offsetWidth", { configurable: true, value: SPINE });

  return shelf;
};

let clock = 0;

const fire = (send: (init: PointerEventInit) => void, x: number, ms: number) => {
  clock += ms;

  const now = vi.spyOn(performance, "now").mockReturnValue(clock);

  send({ clientX: x, button: 0, pointerId: 1 });
  now.mockRestore();
};

const grab = (x: number) => fire(init => fireEvent.pointerDown(must(spine()), init), x, 0);

const move = (x: number, ms: number) => fire(init => fireEvent.pointerMove(must(spine()), init), x, ms);

const release = (ms = 0) => fire(init => fireEvent.pointerUp(must(spine()), init), 0, ms);

it("pa8b_an_open_pad_has_no_back_control_and_the_spine_names_the_pad", async () => {
  expect(spine()).toBeNull();
  await openPad();

  expect(document.querySelector(".pad-back")).toBeNull();
  expect(screen.getByRole("button", { name: "plan", expanded: true })).toBe(spine());
});

it("pa8b_a_click_or_enter_on_the_spine_shuts_the_pad_and_a_second_press_reopens_it", async () => {
  await openPad();
  fireEvent.click(must(spine()));
  await waitFor(() => expect(centre()).toBeNull());
  expect(screen.getByRole("button", { name: "plan", expanded: false })).toBe(spine());
  expect(pull()).toBe(1);

  fireEvent.click(must(spine()));
  await waitFor(() => expect(centre()).not.toBeNull());
  await waitFor(() => expect(pull()).toBe(0));
});

it("pa8b_a_rail_row_change_forgets_the_spine_and_no_pad_shows_none", async () => {
  const { connected } = await openPad();

  fireEvent.keyDown(document.body, { key: "Escape" });
  await waitFor(() => expect(centre()).toBeNull());
  expect(spine()).not.toBeNull();

  connected.rail.select(AGENT.id);
  await waitFor(() => expect(spine()).toBeNull());
});

it("pa8b_a_drag_tracks_the_pointer_and_resists_past_an_end", async () => {
  await openPad();
  grab(100);
  move(300, 16);
  expect(pull()).toBeCloseTo(200 / EXTENT);
  expect(centre()?.dataset.moving).toBe("true");

  move(100 + EXTENT + 400, 16);
  expect(pull()).toBeGreaterThan(1);
  expect(pull()).toBeLessThan((EXTENT + 400) / EXTENT);

  move(-300, 16);
  expect(pull()).toBeLessThan(0);
  expect(pull()).toBeGreaterThan(-400 / EXTENT);
});

it("pa8b_a_fast_release_follows_the_direction_and_a_paused_release_settles_by_position", async () => {
  await openPad();
  grab(100);
  move(150, 10);
  move(250, 10);
  release(10);
  await waitFor(() => expect(centre()).toBeNull());

  grab(900);
  move(850, 16);
  move(100, 16);
  move(300, 16);
  move(100 + EXTENT * 0.8, 16);
  release(200);
  await waitFor(() => expect(centre()).toBeNull());
  expect(spine()?.getAttribute("aria-expanded")).toBe("false");

  grab(500);
  move(450, 16);
  move(-100, 16);
  release(200);
  await waitFor(() => expect(pull()).toBe(0));
  expect(centre()).not.toBeNull();
});

it("pa8b_a_grab_during_the_animation_continues_from_where_the_pad_is", async () => {
  await openPad();
  fireEvent.click(must(spine()));
  await waitFor(() => expect(pull()).toBeGreaterThan(0));

  const mid = pull();

  grab(400);
  move(450, 16);
  expect(pull()).toBeCloseTo(mid + 50 / EXTENT, 1);
});

it("pa8b_reduced_motion_jumps_to_the_end_state", async () => {
  const { createPull } = await import("../ui/pull");
  const settled: boolean[] = [];
  const pulled = createPull({ extent: () => 100, shut: () => false, reduced: () => true, now: () => 0, begin: () => {}, settle: shut => settled.push(shut) });

  pulled.press(100);
  expect(settled).toEqual([true]);
  expect(pulled.position()).toBeNull();
});
