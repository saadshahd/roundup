import { createRoot, flush } from "solid-js";
import { fireEvent } from "@solidjs/testing-library";
import { afterEach, beforeEach, expect, it } from "vitest";
import { readFileSync } from "node:fs";
import { activateSurface, STACK_BASE, bindSurface, releaseSurface, surfaceRank, topSurface, type SurfaceId } from "./surfaceStack";

const ids: SurfaceId[] = ["centre", "board", "pad", "drawer"];

let dispose = () => {};

const mount = () => {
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
  const node = mount();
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

it("u9870c_four_open_surfaces_keep_distinct_ranks", () => {
  const pad = bind("pad", true);
  const board = bind("board", true);
  const centre = bind("centre", false);
  const drawer = bind("drawer", true);

  fireEvent.pointerDown(centre);
  flush();

  expect(new Set([pad, board, centre, drawer].map(zOf)).size).toBe(4);
});

const layer = (name: string) => Number(new RegExp(`--layer-${name}: (\\d+);`).exec(readFileSync(`${__dirname}/../tokens.css`, "utf8"))?.[1]);

it("u9870c_a_menu_opened_from_either_surface_stays_above_both", () => {
  const centre = bind("centre", false);
  const others = (["pad", "board", "drawer"] as const).map(id => bind(id, true));
  fireEvent.pointerDown(centre);
  flush();
  const top = Math.max(...[centre, ...others].map(zOf));

  expect(zOf(centre)).toBeGreaterThan(layer("popover"));
  expect(STACK_BASE).toBeGreaterThanOrEqual(layer("popover"));

  for (const tier of ["dialog", "menu", "tooltip", "toast"]) expect(layer(tier)).toBeGreaterThan(top);
});
