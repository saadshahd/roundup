import { waitFor } from "@solidjs/testing-library";
import { expect, it } from "vitest";
import { copy } from "./copy";
import { file, fileRows, open, region, setUpView, showing } from "./viewHarness";

setUpView();


const row = (path: string) => [...region().querySelectorAll<HTMLElement>('[data-row="file"]')].find(each => each.dataset.path === path);

const nameOf = (path: string) => row(path)?.querySelector(".path-name")?.textContent ?? "";

const folderOf = (path: string) => row(path)?.querySelector(".path-end")?.textContent;

const said = (path: string) => row(path)?.getAttribute("aria-label") ?? "";

it("u8027a_a_file_row_names_its_file_and_counts_and_shows_no_path", async () => {
  const folder = "src/gaps/composition-commutes-like-arithmetic/worlds/compose-or-refuse";
  const path = `${folder}/bake.ts`;

  await open(() => ({ files: [file(path), file(`${folder}/rise.ts`)] }));
  await showing(path);
  expect(path.endsWith(`/${nameOf(path)}`)).toBe(true);
  expect(nameOf(path).includes("/")).toBe(false);
  expect(row(path)?.textContent?.includes(copy.addedLines(1))).toBe(true);
  expect(row(path)?.textContent?.includes(folder)).toBe(false);
  expect(said(path).startsWith(path)).toBe(true);
});

it("u8027b_two_file_rows_of_one_group_sharing_a_name_both_name_their_folder_and_a_unique_one_names_none", async () => {
  const [first, second, unique] = ["pkg/tests/a/index.ts", "pkg/tests/b/index.ts", "pkg/tests/a/bake.ts"];

  await open(() => ({ files: [file(first), file(unique), file(second)] }));
  await waitFor(() => expect(fileRows()).toHaveLength(3));
  expect([folderOf(first), folderOf(second), folderOf(unique)]).toEqual(["a/", "b/", undefined]);
});
