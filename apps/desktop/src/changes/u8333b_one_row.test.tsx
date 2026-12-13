import { screen, waitFor, within } from "@solidjs/testing-library";
import { expect, it } from "vitest";
import { copy } from "./copy";
import { closeButton, counted, landed, lensGroup, moduleRow, openPaths, region, setUpView, showing, there } from "./viewHarness";
import { take } from "./noteHarness";

setUpView();


const FILES = [counted("crates/a/src/x.rs", 3, 1), counted("crates/a/src/y.rs", 2, 0), counted("crates/b/src/z.rs", 4, 2)];

const head = () => there(region().querySelector<HTMLElement>(".module-head"));

const pathRows = () => region().querySelectorAll(".diff-header");

it("u8333b_the_list_starts_with_its_tabs", async () => {
  await landed(() => ({ files: FILES }));
  await showing("crates/a/src/x.rs");

  const side = there(region().querySelector<HTMLElement>(".changes-side"));
  const bar = there(side.querySelector<HTMLElement>(".changes-bar"));

  expect(side.firstElementChild).toBe(bar);
  expect(bar.contains(lensGroup().getByRole("radio", { name: /^Modules \d+$/ }))).toBe(true);
});

it("cvf1a_the_first_row_holds_path_counts_and_close", async () => {
  await landed(() => ({ files: FILES }));
  take(moduleRow("crates/b"));
  await showing("crates/b/src/z.rs");

  const row = within(head());

  expect(head().textContent).toMatch(/\+4.*-2/);
  expect(row.queryByRole("button", { name: /^Send notes/ })).toBeNull();
  row.getByRole("button", { name: /^Note on / });
  expect(screen.getAllByRole("button", { name: copy.closeChanges })).toHaveLength(1);
  expect(closeButton()).toBeTruthy();
});

it("u8702_no_file_has_a_path_row_of_its_own", async () => {
  await landed(() => ({ files: FILES }));
  take(moduleRow("crates/a"));
  await showing("crates/a/src/x.rs");
  await waitFor(() => expect(openPaths()).toEqual(["crates/a/src/x.rs", "crates/a/src/y.rs"]));
  expect(pathRows().length).toBe(0);
});
