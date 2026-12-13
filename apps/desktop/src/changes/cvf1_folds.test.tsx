import { cleanup, fireEvent, screen, waitFor, within } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import type { ChangedFile } from "@contracts/agent/ChangedFile";
import { storageIdle, useBrowserStorage } from "../state/storage";
import { copy } from "./copy";
import { counted, landed, moduleKeys, moduleRow, openPaths, press, region, setUpView, showing } from "./viewHarness";

setUpView();


const f = (path: string, blob = "one"): ChangedFile => ({ ...counted(path, 2, 1), blob: `${path}@${blob}` });

const X = "crates/a/src/x.rs";

const Y = "crates/a/src/y.rs";

const Z = "crates/b/src/z.rs";

const FILES = [f(X), f(Y), f(Z)];

const KEY = "roundup:changes-folds";

afterEach(async () => { await storageIdle(); localStorage.clear(); });

const line = (path: string) => screen.getByRole("button", { name: copy.fileLine(path) });

const stored = () => JSON.parse(localStorage.getItem(KEY) ?? "{}");

const openA = async (files: () => { files: ChangedFile[] } = () => ({ files: FILES })) => {
  const mounted = await landed(files);

  fireEvent.click(moduleRow("crates/a"));
  await waitFor(() => expect(openPaths()).toEqual([X, Y]));

  return mounted;
};

it("cvf1a_no_control_or_key_marks_an_item", async () => {
  await openA();
  expect(screen.queryByRole("button", { name: /viewed/i })).toBeNull();
  press("v");
  press(" ");
  expect(moduleKeys()).toEqual(["m:crates/a", "m:crates/b"]);
  expect(JSON.stringify(Object.keys(localStorage))).not.toMatch(/viewed/);
});

it("cvf1a_every_row_stays_listed_after_each_item_is_read", async () => {
  await landed(() => ({ files: FILES }));
  fireEvent.click(moduleRow("crates/a"));
  await showing(X);
  fireEvent.click(moduleRow("crates/b"));
  await showing(Z);
  expect(moduleKeys()).toEqual(["m:crates/a", "m:crates/b"]);
  expect(moduleRow("crates/a").getAttribute("aria-label")).not.toMatch(/viewed/i);
});

it("cvf1b_every_file_has_a_name_line_with_chevron_path_and_counts", async () => {
  await openA();

  const first = line(X);

  expect(first.getAttribute("aria-expanded")).toBe("true");
  expect(first.textContent).toContain(`${copy.addedLines(2)} ${copy.removedLines(1)}`);
  expect(first.querySelector("svg")).not.toBeNull();
});

it("cvf1b_a_click_on_the_line_folds_and_a_second_click_unfolds", async () => {
  const { calls } = await openA();
  const reads = calls("agent.compareFile");

  fireEvent.click(line(X));
  await waitFor(() => expect(line(X).getAttribute("aria-expanded")).toBe("false"));
  expect(region().querySelector(`[data-path="${X}"] .diff-reader`)).toBeNull();
  expect(region().querySelector(`[data-path="${Y}"] .diff-reader`)).not.toBeNull();
  expect(calls("agent.compareFile")).toBe(reads);
  fireEvent.click(line(X));
  await waitFor(() => expect(line(X).getAttribute("aria-expanded")).toBe("true"));
  await waitFor(() => expect(region().querySelector(`[data-path="${X}"] .diff-reader`)).not.toBeNull());
});

it("cvf1b_a_file_is_unfolded_until_the_user_folds_it", async () => {
  await openA();

  for (const path of [X, Y]) expect(line(path).getAttribute("aria-expanded")).toBe("true");
  expect(localStorage.getItem(KEY)).toBeNull();
});

it("cvf1b_a_fold_holds_after_closing_and_after_a_restart", async () => {
  await openA();
  fireEvent.click(line(Y));
  await storageIdle();
  expect(stored()).toEqual({ a: { [Y]: `${Y}@one` } });

  cleanup();
  useBrowserStorage(localStorage);
  await openA();
  expect(line(Y).getAttribute("aria-expanded")).toBe("false");
  expect(line(X).getAttribute("aria-expanded")).toBe("true");
});

it("cvf1b_the_first_draw_knows_every_fold", async () => {
  localStorage.setItem(KEY, JSON.stringify({ a: { [X]: `${X}@one` } }));
  useBrowserStorage(localStorage);
  await openA();
  expect(line(X).getAttribute("aria-expanded")).toBe("false");
  expect(region().querySelector(`[data-path="${X}"] .diff-reader`)).toBeNull();
});

it("cvf1b_an_unreadable_or_unwritable_store_leaves_the_folds_in_memory", async () => {
  await openA();
  const refuse = Storage.prototype.setItem;

  Storage.prototype.setItem = () => { throw new Error("full"); };

  try {
    fireEvent.click(line(X));
    await waitFor(() => expect(line(X).getAttribute("aria-expanded")).toBe("false"));
    await storageIdle();
    expect(line(X).getAttribute("aria-expanded")).toBe("false");
  } finally {
    Storage.prototype.setItem = refuse;
  }
});

it("cvf1b_a_fold_of_a_file_that_left_the_listing_is_dropped", async () => {
  let list = FILES;
  const { connected } = await openA(() => ({ files: list }));

  fireEvent.click(line(X));
  await storageIdle();
  list = FILES.filter(file => file.path !== X);
  await connected.owned.refresh("a");
  await waitFor(() => expect(openPaths()).toEqual([Y]));
  fireEvent.click(line(Y));
  await storageIdle();
  expect(stored()).toEqual({ a: { [Y]: `${Y}@one` } });
});

const dots = () => within(region()).queryAllByRole("img", { name: copy.changedSinceFolded });

it("cvf1c_a_changed_folded_file_stays_folded_and_shows_its_dot", async () => {
  let list = FILES;
  const { connected } = await openA(() => ({ files: list }));

  fireEvent.click(line(X));
  expect(dots()).toHaveLength(0);
  list = FILES.map(file => file.path === X ? f(X, "two") : file);
  await connected.owned.refresh("a");
  await waitFor(() => expect(dots()).toHaveLength(1));
  expect(line(X).getAttribute("aria-expanded")).toBe("false");
  expect(line(X).contains(dots()[0] ?? null)).toBe(true);
});

it("cvf1c_unfolding_clears_the_dot_and_folding_again_records_the_new_content", async () => {
  let list = FILES;
  const { connected } = await openA(() => ({ files: list }));

  fireEvent.click(line(X));
  list = FILES.map(file => file.path === X ? f(X, "two") : file);
  await connected.owned.refresh("a");
  await waitFor(() => expect(dots()).toHaveLength(1));
  fireEvent.click(line(X));
  await waitFor(() => expect(dots()).toHaveLength(0));
  fireEvent.click(line(X));
  await storageIdle();
  expect(stored()).toEqual({ a: { [X]: `${X}@two` } });
  expect(dots()).toHaveLength(0);
});

it("cvf1c_a_write_to_another_file_leaves_the_dot_alone", async () => {
  let list = FILES;
  const { connected } = await openA(() => ({ files: list }));

  fireEvent.click(line(X));
  list = FILES.map(file => file.path === Y ? f(Y, "two") : file);
  await connected.owned.refresh("a");
  await waitFor(() => expect(region().querySelector(`[data-path="${Y}"]`)).not.toBeNull());
  expect(dots()).toHaveLength(0);
});

it("cvf1c_a_fold_makes_no_call", async () => {
  const { app } = await openA();
  const before = app.calls.length;

  fireEvent.click(line(X));
  await storageIdle();
  expect(app.calls.length).toBe(before);
});
