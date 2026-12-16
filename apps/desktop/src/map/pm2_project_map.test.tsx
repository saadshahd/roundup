import { cleanup, fireEvent, render, screen, waitFor, within } from "@solidjs/testing-library";
import { animate } from "motion";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { mountNavigation } from "../testing/navigationFixture";
import { RpcError } from "../app/seam";
import { railCallsTo } from "../rail/railFixture";
import { App } from "../App";
import { createFakeApp } from "../testing/fakeApp";
import { fakeEmulators } from "../terminal/paneHarness";
import { runAction } from "../keys/actions";
import { endLeader } from "../keys/registry";

// ESM exports are non-configurable: spy mode lets the scenario record the zoom's `animate` calls and hold their handles.
// eslint-disable-next-line anti-slop/no-module-mocking
vi.mock("motion", { spy: true });

const animations = { complete: vi.fn(), settle: true };

const calls = () => vi.mocked(animate).mock.calls;

const lines = (count: number) => count;

const file = (path: string, size: number) => ({ path, lines: lines(size) });

const PROJECT = {
  files: [file("crates/agents/src/a.rs", 500), file("crates/agents/src/b.rs", 300), file("crates/contracts/c.rs", 200), file("apps/desktop/src/x.ts", 800), file("apps/desktop/package.json", 5), file("README.md", 50)],
  directories: [{ path: "", description: null }, { path: "crates", description: "The Rust crates" }],
};

const stage = (width: number, height: number) => {
  const own = (name: "clientWidth" | "clientHeight", value: number) => Object.defineProperty(HTMLElement.prototype, name, { configurable: true, get() { return this instanceof HTMLElement && this.classList.contains("map-stage") ? value : 0; } });

  own("clientWidth", width);
  own("clientHeight", height);
};

beforeEach(() => {
  animations.complete.mockClear();
  animations.settle = true;
  vi.mocked(animate).mockReset();
  // SAFETY: the zoom reads only `complete` and `finished` from the handle `animate` returns.
  // eslint-disable-next-line anti-slop/no-chained-type-assertions
  vi.mocked(animate).mockImplementation(() => ({ complete: animations.complete, finished: animations.settle ? Promise.resolve() : new Promise(() => {}) }) as unknown as ReturnType<typeof animate>);
  stage(1000, 600);
});

afterEach(() => { cleanup(); localStorage.clear(); sessionStorage.clear(); });

const mounted = async (project: typeof PROJECT = PROJECT, reduced = true) => {
  const view = await mountNavigation(false, 1, 3, reduced);

  view.daemon.handlers["project.map"] = () => project;
  view.connected().rail.select(null);

  return view;
};

const open = async (view: Awaited<ReturnType<typeof mounted>>) => {
  fireEvent.click(within(screen.getByRole("group", { name: "Nothing selected" })).getByRole("button", { name: "Map" }));
  await screen.findByRole("region", { name: "Map" });
  await waitFor(() => expect(tiles().length).toBeGreaterThan(0));

  return view;
};

const element = (selector: string) => {
  const found = document.querySelector(selector);

  if (!found) throw new Error(`no ${selector}`);

  return found;
};

const tiles = () => [...document.querySelectorAll<HTMLButtonElement>(".map-level:not([inert]) .map-tile")];

const names = () => tiles().map(tile => tile.querySelector(".map-tile-name")?.textContent);

const tile = (name: string) => {
  const found = tiles().find(each => each.querySelector(".map-tile-name")?.textContent === name);

  if (!found) throw new Error(`no tile ${name}`);

  return found;
};

const crumbs = () => [...document.querySelectorAll(".map-crumbs .map-crumb")].map(crumb => crumb.textContent);

const key = (code: string, target: Element = document.activeElement ?? document.body) => fireEvent.keyDown(target, { key: code, code });

it("pm2a_map_button_and_chord_open_the_map_with_one_call", async () => {
  const view = await mounted();
  fireEvent.keyDown(document.body, { key: "G", code: "KeyG", metaKey: true, shiftKey: true });
  await screen.findByRole("region", { name: "Map" });
  await waitFor(() => expect(tiles().length).toBeGreaterThan(0));

  expect(railCallsTo(view.app, "project.map")).toHaveLength(1);
  expect(names()).toEqual(["crates", "apps/desktop", "+1 smaller"]);
  await waitFor(() => expect(document.activeElement).toBe(tiles()[0]));
});

it("pm2b_click_zooms_in_and_background_crumb_and_escape_zoom_out", async () => {
  const view = await open(await mounted());
  const root = view.connected().project.name;

  fireEvent.click(tile("crates"), { detail: 1 });
  expect(crumbs()).toEqual([root, "crates"]);
  expect(names()).toEqual(["agents/src", "contracts"]);

  fireEvent.click(element(".map-stage"));
  expect(crumbs()).toEqual([root]);

  fireEvent.click(tile("crates"), { detail: 1 });
  fireEvent.click(tile("agents/src"), { detail: 1 });
  expect(crumbs()).toEqual([root, "crates", "src"]);
  fireEvent.click(screen.getByRole("button", { name: root }));
  expect(crumbs()).toEqual([root]);

  fireEvent.click(tile("crates"), { detail: 1 });
  key("Escape");
  expect(crumbs()).toEqual([root]);
  key("Escape");
  await waitFor(() => expect(document.querySelector(".map")).toBeNull());
});

it("pm2b_a_single_child_folder_folds_into_its_tile", async () => {
  const view = await open(await mounted());

  fireEvent.click(tile("apps/desktop"), { detail: 1 });
  expect(crumbs()).toEqual([view.connected().project.name, "desktop"]);
  expect(names()).toEqual(["src", "+1 smaller"]);
});

it("pm2b_small_and_surplus_tiles_gather_in_one_smaller_tile", async () => {
  const many = { files: Array.from({ length: 100 }, (_, at) => file(`f${String(at).padStart(3, "0")}.ts`, 200 - at)), directories: [] };
  await open(await mounted(many));

  const shown = names();
  const smaller = shown.at(-1) ?? "";
  const count = Number(/^\+(\d+) smaller$/.exec(smaller)?.[1]);

  expect(shown.filter(name => name?.endsWith("smaller"))).toHaveLength(1);
  expect(shown.length - 1 + count).toBe(100);
  fireEvent.click(tile(smaller));
  const inner = names();
  const rest = Number(/^\+(\d+) smaller$/.exec(inner.at(-1) ?? "")?.[1] ?? 0);

  expect(inner.length - (rest > 0 ? 1 : 0) + rest).toBe(count);
});

it("pm2c_tab_walks_tiles_in_size_order_and_enter_opens_at_once", async () => {
  await open(await mounted());
  const before = calls().length;

  expect(names()).toEqual(["crates", "apps/desktop", "+1 smaller"]);
  fireEvent.click(tile("crates"), { detail: 0 });

  expect(names()).toEqual(["agents/src", "contracts"]);
  expect(document.activeElement).toBe(tiles()[0]);
  expect(calls()).toHaveLength(before);
});

it("pm2c_a_resize_while_focus_is_outside_the_map_leaves_focus_where_it_was", async () => {
  const observed: ((entries: unknown[]) => void)[] = [];

  vi.stubGlobal("ResizeObserver", class { constructor(callback: (entries: unknown[]) => void) { observed.push(callback); } observe() {} unobserve() {} disconnect() {} });
  await open(await mounted());
  const outside = document.body.appendChild(document.createElement("button"));

  outside.focus();
  stage(700, 500);

  for (const resized of observed) resized([]);
  await waitFor(() => expect(tiles()[0]?.style.width).not.toBe(""));
  await Promise.resolve();

  expect(document.activeElement).toBe(outside);
  outside.remove();
  vi.unstubAllGlobals();
});

it("pm2c_a_click_during_a_zoom_ends_it_and_starts_the_next", async () => {
  animations.settle = false;
  await open(await mounted(PROJECT, false));

  fireEvent.click(tile("crates"), { detail: 1 });
  expect(calls()).toHaveLength(2);
  expect(animations.complete).not.toHaveBeenCalled();

  fireEvent.click(tile("contracts"), { detail: 1 });
  expect(animations.complete).toHaveBeenCalledTimes(2);
  expect(calls()).toHaveLength(4);
});

it("pm2d_a_zoom_animates_two_elements_with_transform_and_opacity", async () => {
  await open(await mounted(PROJECT, false));
  fireEvent.click(tile("crates"), { detail: 1 });

  expect(calls()).toHaveLength(2);
  expect(new Set(calls().map(call => call[0])).size).toBe(2);
  expect(calls().every(call => call[0] instanceof Element && call[0].classList.contains("map-level"))).toBe(true);

  for (const call of calls()) expect(Object.keys(call[1]).sort()).toEqual(["opacity", "transform"]);
});

it("pm2d_reduced_motion_fades_without_scaling", async () => {
  await open(await mounted(PROJECT, true));
  fireEvent.click(tile("crates"), { detail: 1 });

  expect(calls()).toHaveLength(2);

  for (const call of calls()) expect(Object.keys(call[1])).toEqual(["opacity"]);
});

it("pm2e_a_file_tile_calls_open_in_editor_with_the_joined_path", async () => {
  const view = await open(await mounted());

  fireEvent.click(tile("crates"), { detail: 1 });
  fireEvent.click(tile("agents/src"), { detail: 1 });
  fireEvent.click(tile("a.rs"), { detail: 1 });
  await waitFor(() => expect(view.app.editorOpened).toEqual(["/p/crates/agents/src/a.rs"]));

  view.app.editorFailure = new RpcError(-32603, "no editor");
  fireEvent.click(tile("b.rs"), { detail: 1 });
  expect(await screen.findByText(/Could not open b\.rs/)).not.toBeNull();
});

it("pm2f_a_rail_pick_closes_the_map_and_the_next_opening_reads_again", async () => {
  const view = await open(await mounted());

  fireEvent.click(tile("crates"), { detail: 1 });
  fireEvent.click(element('.rail-row[data-id="a1"]'));
  await waitFor(() => expect(document.querySelector(".map")).toBeNull());
  expect(view.connected().rail.selected()).toBe("a1");

  view.connected().rail.select(null);
  await screen.findByRole("group", { name: "Nothing selected" });
  await open(view);
  expect(railCallsTo(view.app, "project.map")).toHaveLength(2);
  expect(crumbs()).toEqual([view.connected().project.name]);
});

it("pm2g_the_entering_layer_mounts_with_its_start_transform", async () => {
  await open(await mounted(PROJECT, false));
  fireEvent.click(tile("crates"), { detail: 1 });

  const entering = calls().map(call => call[0]).find(target => target instanceof HTMLElement && target.style.opacity === "0");

  expect(entering instanceof HTMLElement ? Number(/scale\(([\d.e-]+)\)/.exec(entering.style.transform)?.[1]) : Number.NaN).toBeLessThanOrEqual(1);
});

it("pm2g_no_text_in_the_leaving_layer_takes_a_scale_above_one", async () => {
  await open(await mounted(PROJECT, false));
  const leaving = element(".map-level");

  fireEvent.click(tile("crates"), { detail: 1 });
  fireEvent.click(tile("agents/src"), { detail: 1 });
  fireEvent.click(element(".map-stage"), { detail: 1 });

  const scales = calls().filter(call => call[0] === leaving).flatMap(call => [call[1].transform].flat().map(value => Number(/scale\(([\d.]+)\)/.exec(String(value))?.[1])));

  expect(scales.length).toBeGreaterThan(0);

  for (const scale of scales) expect(scale).toBeLessThanOrEqual(1);
});

it("pm2g_reduced_motion_keeps_the_fade", async () => {
  await open(await mounted(PROJECT, true));
  fireEvent.click(tile("crates"), { detail: 1 });

  for (const call of calls()) expect(Object.keys(call[1])).toEqual(["opacity"]);
});

it("pm2h_a_hovered_tile_shows_no_tooltip", async () => {
  await open(await mounted());
  fireEvent.pointerEnter(tile("crates"));
  fireEvent.pointerMove(tile("crates"));
  fireEvent.focus(tile("crates"));

  expect(screen.queryByRole("tooltip")).toBeNull();
});

it("pm2h_a_click_on_a_folder_opens_no_tooltip_during_or_after_the_zoom", async () => {
  animations.settle = false;
  await open(await mounted(PROJECT, false));
  fireEvent.pointerEnter(tile("crates"));
  fireEvent.click(tile("crates"), { detail: 1 });
  expect(screen.queryByRole("tooltip")).toBeNull();

  animations.settle = true;
  fireEvent.click(tile("agents/src"), { detail: 1 });
  await waitFor(() => expect(document.querySelectorAll(".map-level")).toHaveLength(1));
  expect(screen.queryByRole("tooltip")).toBeNull();
});

const twoProjects = async () => {
  const app = createFakeApp();
  const reads = { "/two": 0, "/one": 0 };

  for (const path of ["/two", "/one"] as const) {
    app.add(path);
    app.of(path).handlers["rail.tree"] = () => [];
    app.of(path).handlers["terminal.list"] = () => [];
    app.of(path).handlers["project.map"] = () => {
      reads[path]++;

      return PROJECT;
    };
  }

  const emulators = fakeEmulators();

  render(() => <App app={app} reducedMotion={() => true} clock={() => 0} createEmulator={emulators.factory} />);
  await screen.findByRole("group", { name: "Nothing selected" });
  fireEvent.click(screen.getByRole("tab", { name: /^one/ }));
  await waitFor(() => expect(screen.getByRole("tab", { name: /^one/ }).getAttribute("aria-selected")).toBe("true"));
  fireEvent.click(screen.getByRole("tab", { name: /^two/ }));
  await waitFor(() => expect(screen.getByRole("tab", { name: /^two/ }).getAttribute("aria-selected")).toBe("true"));

  const mapKey = () => fireEvent.keyDown(document.body, { key: "G", code: "KeyG", metaKey: true, shiftKey: true });
  const shownMaps = () => document.querySelectorAll(".pane-host:not([data-inactive]) .map-stage").length;
  const allMaps = () => document.querySelectorAll(".map-stage").length;

  return { app, reads, mapKey, shownMaps, allMaps };
};

it("pm2i_every_map_entry_opens_the_map_of_the_shown_project", async () => {
  const entries = {
    chord: (project: Awaited<ReturnType<typeof twoProjects>>) => project.mapKey(),
    button: () => fireEvent.click(within(screen.getByRole("group", { name: "Nothing selected" })).getByRole("button", { name: "Map" })),
    action: () => {
      runAction("map.open");
    },
  };

  for (const entry of Object.values(entries)) {
    const project = await twoProjects();

    entry(project);
    await waitFor(() => expect(project.shownMaps()).toBe(1));
    expect(project.reads["/two"]).toBe(1);
    expect(project.reads["/one"]).toBe(0);
    expect(project.allMaps()).toBe(1);
    cleanup();
    endLeader();
  }
});

it("pm2k_a_refusing_shown_project_never_hands_the_chord_to_another", async () => {
  const project = await twoProjects();

  project.app.exitDaemon({ code: 1 }, "/two");
  project.mapKey();
  await new Promise(resolve => setTimeout(resolve, 20));
  expect(project.reads).toEqual({ "/two": 0, "/one": 0 });
  expect(project.allMaps()).toBe(0);
});
