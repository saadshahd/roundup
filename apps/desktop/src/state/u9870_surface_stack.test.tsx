import { createRoot, flush } from "solid-js";
import { fireEvent } from "@solidjs/testing-library";
import { afterEach, beforeEach, expect, it } from "vitest";
import { activateSurface, bindSurface, releaseSurface, surfaceRank, topSurface, type SurfaceId } from "./surfaceStack";

const ids: SurfaceId[] = ["centre", "board", "pad", "drawer"];

const DIALOG_TIER = 4;

let dispose = () => {};

const mount = (id: SurfaceId) => {
  const node = document.body.appendChild(document.createElement("section"));
  node.tabIndex = -1;

  return node;
};


const zOf = (node: HTMLElement) => Number(node.style.zIndex || 0);

beforeEach(() => {
  for (const id of ids) releaseSurface(id);
});

afterEach(() => { dispose(); document.body.replaceChildren(); });

const bind = (id: SurfaceId, withOpen: boolean) => {
  const node = mount(id);
  createRoot(stop => { dispose = (prev => () => { prev(); stop(); })(dispose); bindSurface({ id, element: () => node, open: withOpen ? () => true : undefined }); });
  flush();

  return node;
};

it("u9870a_the_last_activated_surface_is_topmost", () => {
  const board = bind("board", true);
  const settings = bind("centre", false);
  activateSurface("centre");
  flush();

  expect(topSurface()).toBe("centre");
  fireEvent.pointerDown(board);
  flush();
  expect(topSurface()).toBe("board");
  fireEvent.focusIn(settings);
  flush();
  expect(topSurface()).toBe("centre");
});

it("u9870a_closing_the_top_surface_exposes_the_previous_one", () => {
  bind("board", true);
  bind("centre", false);
  activateSurface("centre");
  flush();
  releaseSurface("centre");
  flush();

  expect(topSurface()).toBe("board");
});

it("u9870b_activating_the_centre_raises_it_above_every_float", () => {
  const drawer = bind("drawer", true);
  const board = bind("board", true);
  const centre = bind("centre", false);

  expect(zOf(centre)).toBe(0);
  fireEvent.pointerDown(centre);
  flush();
  expect(topSurface()).toBe("centre");
  expect(surfaceRank("centre")).toBeGreaterThan(surfaceRank("drawer"));
  expect(surfaceRank("centre")).toBeGreaterThan(surfaceRank("board"));
  expect(zOf(centre)).toBeGreaterThan(zOf(drawer));
  expect(zOf(centre)).toBeGreaterThan(zOf(board));
});

it("u9870c_four_open_surfaces_stay_below_the_dialog_tier", () => {
  const pad = bind("pad", true);
  const board = bind("board", true);
  const centre = bind("centre", false);
  const drawer = bind("drawer", true);

  fireEvent.pointerDown(centre);
  flush();

  for (const node of [pad, board, centre, drawer]) expect(zOf(node)).toBeLessThan(DIALOG_TIER);
});
