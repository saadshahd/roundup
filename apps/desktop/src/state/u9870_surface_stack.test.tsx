import { createRoot, flush } from "solid-js";
import { fireEvent } from "@solidjs/testing-library";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { activateSurface, bindSurface, releaseSurface, topSurface, type SurfaceId } from "./surfaceStack";

const ids: SurfaceId[] = ["centre", "board", "pad", "drawer"];

const MENU_TIER = 5;

let dispose = () => {};

let nodes: Record<string, HTMLElement> = {};

const mount = (id: SurfaceId) => {
  const node = document.body.appendChild(document.createElement("section"));
  node.tabIndex = -1;

  nodes[id] = node;

  return node;
};


const zOf = (node: HTMLElement) => Number(node.style.zIndex || 0);

const topAt = () => Object.values(nodes).sort((a, b) => zOf(b) - zOf(a))[0];

beforeEach(() => {
  for (const id of ids) releaseSurface(id);
  nodes = {};
  document.elementFromPoint = vi.fn(() => topAt() ?? null);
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

  expect(document.elementFromPoint(1, 1)).toBe(settings);
  fireEvent.pointerDown(board);
  flush();
  expect(document.elementFromPoint(1, 1)).toBe(board);
  fireEvent.focusIn(settings);
  flush();
  expect(document.elementFromPoint(1, 1)).toBe(settings);
});

it("u9870a_closing_the_top_surface_exposes_the_previous_one", () => {
  const board = bind("board", true);
  bind("centre", false);
  activateSurface("centre");
  flush();
  releaseSurface("centre");
  flush();

  expect(topSurface()).toBe("board");
  expect(document.elementFromPoint(1, 1)).toBe(board);
});

it("u9870b_activating_the_centre_raises_it_above_every_float", () => {
  const drawer = bind("drawer", true);
  const board = bind("board", true);
  const centre = bind("centre", false);

  expect(zOf(centre)).toBe(0);
  fireEvent.pointerDown(centre);
  flush();
  expect(document.elementFromPoint(1, 1)).toBe(centre);
  expect(zOf(centre)).toBeGreaterThan(zOf(drawer));
  expect(zOf(centre)).toBeGreaterThan(zOf(board));
});

it("u9870c_a_menu_opened_from_either_surface_stays_above_both", () => {
  const board = bind("board", true);
  const centre = bind("centre", false);
  const drawer = bind("drawer", true);

  fireEvent.pointerDown(centre);
  flush();

  for (const node of [board, centre, drawer]) expect(zOf(node)).toBeLessThan(MENU_TIER);
});
