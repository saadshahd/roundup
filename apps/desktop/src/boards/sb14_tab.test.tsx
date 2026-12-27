import { cleanup, fireEvent, waitFor } from "@solidjs/testing-library";
import { afterEach, beforeEach, expect, it } from "vitest";
import { opensOnRelease, speedOf } from "./handle";
import { AGENT_ID, HOME, boardFixture, centre, fakeBoard, uninstallFakeExcalidraw, waitForOpen } from "./boardsFixture";

const HEIGHT = 400;

beforeEach(() => {
  Object.defineProperty(HTMLElement.prototype, "offsetHeight", { configurable: true, get: () => HEIGHT });
  document.documentElement.style.setProperty("--duration-key", "0ms");
});

afterEach(() => {
  cleanup();
  uninstallFakeExcalidraw();
  Reflect.deleteProperty(HTMLElement.prototype, "offsetHeight");
});

const tab = () => {
  const found = document.querySelector<HTMLElement>(".board-tab");

  if (found === null) throw new Error("no board tab");

  return found;
};

const progress = () =>
  Number.parseFloat(document.querySelector<HTMLElement>(".board-frame")?.style.getPropertyValue("--board-progress") ?? "NaN");

const lip = () => {
  const found = document.querySelector<HTMLElement>(".board-lip");

  if (found === null) throw new Error("no board lip");

  return found;
};

const pointer = (type: "pointerdown" | "pointermove" | "pointerup" | "pointercancel", y: number, t: number, target = lip()) => {
  const event = new MouseEvent(type, { clientY: y, button: 0, bubbles: true });

  Object.defineProperty(event, "timeStamp", { value: t });
  target.dispatchEvent(event);
};

it("chv9_the_board_tab_hides_while_changes_is_open", async () => {
  const { connected } = await boardFixture(fakeBoard());

  tab();
  connected.showView("changes");
  await waitFor(() => expect(document.querySelector(".board-tab")).toBeNull());
  connected.hideView("changes");
  await waitFor(() => { tab(); });
});

const shutFixture = () => boardFixture(fakeBoard());

const openFixture = async () => {
  const fixture = await shutFixture();

  fixture.open();
  await waitForOpen();
  await waitFor(() => expect(progress()).toBe(1));

  return fixture;
};

it("sb14_a_drag_tracks_the_pointer_and_rubber_bands_past_an_end", async () => {
  await openFixture();

  pointer("pointerdown", HEIGHT, 0);
  pointer("pointermove", HEIGHT - 100, 500);
  await waitFor(() => expect(progress()).toBeCloseTo((HEIGHT - 100) / HEIGHT));

  pointer("pointermove", HEIGHT - 500, 1000);
  await waitFor(() => expect(progress()).toBeCloseTo(-30 / HEIGHT));

  pointer("pointermove", HEIGHT + 100, 1500);
  await waitFor(() => expect(progress()).toBeCloseTo((HEIGHT + 30) / HEIGHT));

  pointer("pointermove", 0, 1800);
  await waitFor(() => expect(progress()).toBeCloseTo(0));
  pointer("pointerup", 0, 2000);
  await waitFor(() => expect(centre()).toBeNull());
  await waitFor(() => expect(progress()).toBe(0));
});

it("sb14_release_speed_over_100ms_decides_and_a_pause_settles_by_position", () => {
  const down = [{ t: 0, y: 0 }, { t: 60, y: 10 }, { t: 100, y: 60 }];

  expect(speedOf(down, 100)).toBeGreaterThan(0.5);
  expect(opensOnRelease(speedOf(down, 100), 0.1)).toBe(true);
  expect(opensOnRelease(-0.6, 0.9)).toBe(false);
  expect(speedOf([{ t: 0, y: 0 }, { t: 50, y: 200 }, { t: 400, y: 200 }], 400)).toBe(0);
  expect(opensOnRelease(0, 0.6)).toBe(true);
  expect(opensOnRelease(0.4, 0.4)).toBe(false);
});

it("sb14_grabbing_mid_animation_continues_from_the_current_offset", async () => {
  document.documentElement.style.setProperty("--duration-key", "2000ms");
  const fixture = await shutFixture();

  fixture.open();
  await waitForOpen();
  await waitFor(() => expect(progress()).toBeGreaterThan(0.02));

  pointer("pointerdown", 100, 0);
  await waitFor(() => expect(progress()).toBeLessThan(1));
  const grabbed = progress();

  await new Promise(resolve => setTimeout(resolve, 100));
  expect(progress()).toBeCloseTo(grabbed, 5);
  pointer("pointermove", 140, 50);
  await waitFor(() => expect(progress()).toBeCloseTo(grabbed + 40 / HEIGHT));
  pointer("pointerup", 140, 3000);
});

it("sb14_reduced_motion_jumps_to_the_end_state", async () => {
  document.documentElement.style.setProperty("--duration-key", "2000ms");
  const fixture = await shutFixture();

  fixture.connected.reducedMotion = () => true;
  fixture.open();
  await waitForOpen();
  await waitFor(() => expect(progress()).toBe(1), { timeout: 300 });

  await fireEvent.click(lip());
  await waitFor(() => expect(centre()).toBeNull(), { timeout: 300 });
  await waitFor(() => expect(progress()).toBe(0));
});

it("sb14_selecting_another_rail_item_closes_and_selecting_it_again_does_not_reopen", async () => {
  const fixture = await shutFixture();

  fixture.open();
  await waitForOpen();

  fixture.connected.rail.select(AGENT_ID);
  await waitFor(() => expect(centre()).toBeNull());

  fixture.connected.rail.select("home");
  await Promise.resolve();
  expect(centre()).toBeNull();
});

it("sb14_dragging_the_bottom_grip_up_moves_the_board_edge_and_a_flick_shuts_it", async () => {
  await openFixture();

  pointer("pointerdown", HEIGHT, 0, lip());
  pointer("pointermove", HEIGHT - 100, 500, lip());
  await waitFor(() => expect(progress()).toBeCloseTo((HEIGHT - 100) / HEIGHT));
  pointer("pointerup", HEIGHT - 100, 1000, lip());
  await waitFor(() => expect(progress()).toBe(1));
  expect(centre()).not.toBeNull();

  pointer("pointerdown", HEIGHT, 2000, lip());
  pointer("pointermove", HEIGHT - 20, 2020, lip());
  pointer("pointermove", HEIGHT - 100, 2060, lip());
  pointer("pointerup", HEIGHT - 120, 2080, lip());
  await waitFor(() => expect(centre()).toBeNull());
  await waitFor(() => expect(progress()).toBe(0));
});

it("sb14_a_click_on_the_bottom_grip_shuts_the_board_and_the_click_ending_a_drag_does_not", async () => {
  await openFixture();

  pointer("pointerdown", HEIGHT, 0, lip());
  pointer("pointermove", HEIGHT - 100, 500, lip());
  pointer("pointerup", HEIGHT - 100, 1000, lip());
  await fireEvent.click(lip());
  await waitFor(() => expect(progress()).toBe(1));
  expect(centre()).not.toBeNull();

  await fireEvent.click(lip());
  await waitFor(() => expect(centre()).toBeNull());
  await waitFor(() => expect(progress()).toBe(0));
});

it("sb15_the_tab_opens_the_board_and_only_while_it_is_shut", async () => {
  await shutFixture();

  expect(centre()).toBeNull();

  await fireEvent.click(tab());
  await waitForOpen();
  await waitFor(() => expect(progress()).toBe(1));
  expect(document.querySelector(".board-tab")).toBeNull();

  await fireEvent.click(lip());
  await waitFor(() => expect(centre()).toBeNull());
  await waitFor(() => expect(document.querySelector(".board-tab")).not.toBeNull());

  void fireEvent.keyDown(document.body, { code: "KeyS", key: "s", metaKey: true });
  await waitForOpen();
  void fireEvent.keyDown(document.body, { code: "KeyS", key: "s", ctrlKey: true });
  expect(centre()).not.toBeNull();
});

it("sb14_dragging_the_tab_down_follows_the_pointer_and_settles_open_then_the_tab_leaves", async () => {
  await shutFixture();

  pointer("pointerdown", 0, 0, tab());
  pointer("pointermove", 50, 40, tab());
  await waitFor(() => expect(centre()).not.toBeNull());
  expect(document.querySelector(".board-tab")).not.toBeNull();
  await waitFor(() => expect(progress()).toBeCloseTo(50 / HEIGHT));

  pointer("pointermove", 300, 500, tab());
  await waitFor(() => expect(progress()).toBeCloseTo(300 / HEIGHT));
  pointer("pointerup", 300, 1000, tab());
  await waitFor(() => expect(progress()).toBe(1));
  await waitFor(() => expect(document.querySelector(".board-tab")).toBeNull());
  expect(centre()).not.toBeNull();
});

it("sb14_only_a_fully_open_board_claims_the_main_area", async () => {
  const fixture = await shutFixture();
  document.querySelector(".board-frame")?.parentElement?.classList.add("window");
  fixture.open();
  await waitForOpen();
  const claimed = () => document.querySelector(".window [data-main-area], .window[data-main-area]") !== null;

  await waitFor(() => expect(claimed()).toBe(true));
  pointer("pointerdown", HEIGHT, 0);
  pointer("pointermove", HEIGHT / 2, 100);
  await waitFor(() => expect(claimed()).toBe(false));
});

it("sb14_the_tab_shows_a_dot_per_present_agent", async () => {
  const fixture = await shutFixture();

  await waitFor(() => expect(tab().querySelectorAll("[data-tab-dot]")).toHaveLength(1));
  expect(tab().querySelector(`[data-tab-dot="${AGENT_ID}"]`)).not.toBeNull();

  fixture.board.present = [];
  fixture.open();
  await waitForOpen();
  await fireEvent.click(lip());
  await waitFor(() => expect(centre()).toBeNull());
  await waitFor(() => expect(tab().querySelectorAll("[data-tab-dot]")).toHaveLength(0));
});

it("sb14_the_tab_shows_only_where_the_selected_rail_item_has_a_board", async () => {
  const fixture = await shutFixture();

  expect(document.querySelector(".board-tab")).not.toBeNull();

  fixture.connected.rail.select(null);
  await waitFor(() => expect(document.querySelector(".board-tab")).toBeNull());

  fixture.connected.rail.select(HOME);
  await waitFor(() => expect(document.querySelector(".board-tab")).not.toBeNull());
});

for (const end of ["pointerup", "pointercancel"] as const) {
  it(`sb18_a_${end === "pointerup" ? "released" : "cancelled"}_tab_drag_removes_the_tab_from_an_open_board`, async () => {
    await shutFixture();

    pointer("pointerdown", 0, 0, tab());
    pointer("pointermove", 300, 100, tab());
    await waitFor(() => expect(centre()).not.toBeNull());
    pointer(end, 300, 200, tab());
    await waitFor(() => expect(progress()).toBe(1));
    await waitFor(() => expect(document.querySelector(".board-tab")).toBeNull());
  });
}
