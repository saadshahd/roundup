import { waitFor } from "@solidjs/testing-library";
import { expect, it } from "vitest";
import { copy } from "./copy";
import { file, fileRows, moduleRow, open, press, region, setUpView, showing } from "./viewHarness";

setUpView();


const row = (path: string) => [...region().querySelectorAll<HTMLElement>('[data-row="file"]')].find(each => each.dataset.path === path);

const nameOf = (path: string) => row(path)?.querySelector(".changes-row-name")?.textContent ?? "";

const folderOf = (path: string) => row(path)?.querySelector(".changes-row-folder")?.textContent;

const said = (path: string) => row(path)?.getAttribute("aria-label") ?? "";

it("u8027a_a_file_row_names_its_file_and_counts_never_its_path", async () => {
  const path = "src/gaps/composition-commutes-like-arithmetic/worlds/compose-or-refuse/bake.ts";
  const folder = path.split("/").slice(0, -1).join("/");

  await open(() => ({ files: [file(path)] }));
  await showing(path);
  press("ArrowRight", moduleRow(folder));
  await waitFor(() => expect(fileRows()).toEqual([path]));
  expect(path.endsWith(`/${nameOf(path)}`)).toBe(true);
  expect(nameOf(path).includes("/")).toBe(false);
  expect(row(path)?.textContent?.includes(copy.addedLines(1))).toBe(true);
  expect(row(path)?.textContent?.includes(folder)).toBe(false);
  expect(said(path).includes(folder)).toBe(false);
});

it("u8027b_two_file_rows_sharing_a_name_both_name_their_folder_and_a_unique_one_names_none", async () => {
  const [first, second, unique] = ["a/index.ts", "b/index.ts", "a/bake.ts"];

  await open(() => ({ files: [file(first), file(unique), file(second)] }));
  await waitFor(() => { moduleRow("a"); moduleRow("b"); });
  press("ArrowRight", moduleRow("a"));
  await waitFor(() => expect(fileRows()).toHaveLength(2));
  press("ArrowRight", moduleRow("b"));
  await waitFor(() => expect(fileRows()).toHaveLength(3));

  for (const path of [first, second]) {
    expect(path.startsWith(folderOf(path) ?? "?")).toBe(true);
    expect(said(path).startsWith(folderOf(path) ?? "?")).toBe(true);
  }

  expect(folderOf(unique)).toBeUndefined();
  expect(said(unique).includes("/")).toBe(false);
});
