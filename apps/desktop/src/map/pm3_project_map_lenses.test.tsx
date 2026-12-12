import { cleanup, fireEvent, screen, waitFor, within } from "@solidjs/testing-library";
import { animate, animateLayout } from "motion";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { mountNavigation } from "../testing/navigationFixture";
import { railCallsTo } from "../rail/railFixture";

// ESM exports are non-configurable: spy mode lets the scenario record the `animate` and `animateLayout` calls.
// eslint-disable-next-line anti-slop/no-module-mocking
vi.mock("motion", { spy: true });

const PROJECT = {
  files: [
    { path: "big/one.rs", lines: 1000 }, { path: "many/a.rs", lines: 10 }, { path: "many/b.rs", lines: 10 }, { path: "many/c.rs", lines: 10 },
    { path: "many/d.rs", lines: 10 }, { path: "many/e.rs", lines: 10 }, { path: "docs/guide.md", lines: 300 }, { path: "docs/more.md", lines: 100 }, { path: "docs/a.test.ts", lines: 40 },
  ],
  directories: [{ path: "", description: null }],
};

const stage = (width: number, height: number) => {
  const own = (name: "clientWidth" | "clientHeight", value: number) => Object.defineProperty(HTMLElement.prototype, name, { configurable: true, get() { return this instanceof HTMLElement && this.classList.contains("map-stage") ? value : 0; } });

  own("clientWidth", width);
  own("clientHeight", height);
};

beforeEach(() => {
  vi.mocked(animate).mockReset();
  vi.mocked(animateLayout).mockReset();
  // SAFETY: the map reads only `complete` and `finished` from the handle `animate` returns.
  // eslint-disable-next-line anti-slop/no-chained-type-assertions
  vi.mocked(animate).mockImplementation(() => ({ complete: vi.fn(), finished: Promise.resolve() }) as unknown as ReturnType<typeof animate>);
  vi.mocked(animateLayout).mockImplementation((_scope, update) => {
    // SAFETY: the map passes its update function as the second argument.
    const commit = update as () => void;

    commit();

    // SAFETY: the map reads nothing from the builder `animateLayout` returns but wraps it in `Promise.resolve`.
    // eslint-disable-next-line anti-slop/no-chained-type-assertions
    return Promise.resolve() as unknown as ReturnType<typeof animateLayout>;
  });
  stage(1000, 600);
});

afterEach(() => { cleanup(); localStorage.clear(); sessionStorage.clear(); });

const opened = async (reduced: boolean) => {
  const view = await mountNavigation(false, 1, 3, reduced);

  view.daemon.handlers["project.map"] = () => PROJECT;
  view.connected().rail.select(null);
  fireEvent.click(within(screen.getByRole("group", { name: "Nothing selected" })).getByRole("button", { name: "Map" }));
  await screen.findByRole("region", { name: "Map" });
  await waitFor(() => expect(tiles().length).toBeGreaterThan(0));

  return view;
};

const tiles = () => [...document.querySelectorAll<HTMLButtonElement>(".map-level:not([inert]) .map-tile")];

const names = () => tiles().map(tile => tile.querySelector(".map-tile-name")?.textContent);

const tile = (name: string) => {
  const found = tiles().find(each => each.querySelector(".map-tile-name")?.textContent === name);

  if (!found) throw new Error(`no tile ${name}`);

  return found;
};

const crumbs = () => [...document.querySelectorAll(".map-crumbs .map-crumb")].map(crumb => crumb.textContent);

const area = (name: string) => Number.parseFloat(tile(name).style.width.replace(/calc\(([\d.]+)px.*/, "$1")) * Number.parseFloat(tile(name).style.height.replace(/calc\(([\d.]+)px.*/, "$1"));

it("pm3a_files_resizes_the_level_in_view_without_a_new_read", async () => {
  const view = await opened(true);
  const root = view.connected().project.name;

  expect(names()).toEqual(["big", "docs", "many"]);
  expect(area("big")).toBeGreaterThan(area("many"));

  fireEvent.click(screen.getByRole("radio", { name: "Files" }), { detail: 1 });
  await waitFor(() => expect(names()).toEqual(["many", "docs", "big"]));
  expect(area("many")).toBeGreaterThan(area("big"));
  expect(crumbs()).toEqual([root]);

  fireEvent.click(screen.getByRole("radio", { name: "Lines" }), { detail: 1 });
  await waitFor(() => expect(names()).toEqual(["big", "docs", "many"]));
  expect(railCallsTo(view.app, "project.map")).toHaveLength(1);
});

it("pm3a_arrow_keys_and_space_change_the_switch_at_once", async () => {
  await opened(false);
  const lines = screen.getByRole("radio", { name: "Lines" });

  lines.focus();
  fireEvent.keyDown(lines, { key: "ArrowRight", code: "ArrowRight" });
  fireEvent.click(screen.getByRole("radio", { name: "Files" }), { detail: 0 });

  expect(names()).toEqual(["many", "docs", "big"]);
  expect(animateLayout).not.toHaveBeenCalled();
  expect(animate).not.toHaveBeenCalled();
});

it("pm3a_a_pointer_switch_lays_out_every_tile_and_reduced_motion_fades", async () => {
  await opened(false);
  fireEvent.click(screen.getByRole("radio", { name: "Files" }), { detail: 1 });

  await waitFor(() => expect(animateLayout).toHaveBeenCalledTimes(1));
  expect(vi.mocked(animateLayout).mock.calls[0]?.[0]).toBe(document.querySelector(".map-level"));
  expect(animate).not.toHaveBeenCalled();
  cleanup();

  vi.mocked(animateLayout).mockClear();
  await opened(true);
  fireEvent.click(screen.getByRole("radio", { name: "Files" }), { detail: 1 });

  await waitFor(() => expect(animate).toHaveBeenCalledTimes(1));
  expect(Object.keys(vi.mocked(animate).mock.calls[0]?.[1] ?? {})).toEqual(["opacity"]);
  expect(animateLayout).not.toHaveBeenCalled();
});

it("pm3b_kinds_shows_one_tile_per_file_kind_without_a_new_read", async () => {
  const view = await opened(true);

  fireEvent.click(screen.getByRole("radio", { name: "Kinds" }), { detail: 1 });
  await waitFor(() => expect(names()).toEqual(["Code", "Docs", "Tests"]));
  expect(crumbs()).toEqual([view.connected().project.name]);

  fireEvent.click(screen.getByRole("radio", { name: "Files" }), { detail: 1 });
  await waitFor(() => expect(names()).toEqual(["Code", "Docs", "Tests"]));
  expect(area("Code")).toBeGreaterThan(area("Tests"));
  expect(railCallsTo(view.app, "project.map")).toHaveLength(1);
});

it("pm3b_a_file_kind_tile_opens_the_pruned_folder_tree_down_to_its_files", async () => {
  const view = await opened(true);

  fireEvent.click(screen.getByRole("radio", { name: "Kinds" }), { detail: 1 });
  await waitFor(() => expect(names()).toEqual(["Code", "Docs", "Tests"]));
  fireEvent.click(tile("Docs"), { detail: 1 });
  expect(crumbs()).toEqual([view.connected().project.name, "Docs"]);
  expect(names()).toEqual(["docs"]);

  fireEvent.click(tile("docs"), { detail: 1 });
  expect(names()).toEqual(["guide.md", "more.md"]);
  fireEvent.click(tile("more.md"), { detail: 1 });
  await waitFor(() => expect(view.app.editorOpened).toEqual(["/p/docs/more.md"]));

  fireEvent.click(screen.getByRole("radio", { name: "Folders" }), { detail: 1 });
  await waitFor(() => expect(names()).toEqual(["big", "docs", "many"]));
  expect(crumbs()).toEqual([view.connected().project.name]);
});

it("pm3b_kinds_and_folders_switch_by_crossfade_and_reduced_motion_fades", async () => {
  for (const reduced of [false, true]) {
    vi.mocked(animate).mockClear();
    await opened(reduced);
    fireEvent.click(screen.getByRole("radio", { name: "Kinds" }), { detail: 1 });

    await waitFor(() => expect(animate).toHaveBeenCalledTimes(2));
    expect(new Set(vi.mocked(animate).mock.calls.map(call => call[0])).size).toBe(2);

    for (const call of vi.mocked(animate).mock.calls) expect(Object.keys(call[1])).toEqual(["opacity"]);
    cleanup();
  }
});
