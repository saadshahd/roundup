import { fireEvent, screen, waitFor, within } from "@solidjs/testing-library";
import { expect, it } from "vitest";
import { copy } from "./copy";
import { counted, landed, region, section, setUpView, showing, there } from "./viewHarness";

setUpView();


const FILES = [counted("crates/a/src/x.rs", 3, 1), counted("crates/a/src/y.rs", 2, 0), counted("crates/b/src/z.rs", 4, 2)];

it("chv3_the_list_starts_with_its_totals_and_the_find_icon", async () => {
  await landed(() => ({ files: FILES }));
  await showing("crates/a/src/x.rs");

  const head = there(region().querySelector<HTMLElement>(".changes-side > .changes-head:first-child"));

  expect(head.textContent).toContain(`${copy.filesCount(3)}${copy.addedLines(9)}${copy.removedLines(3)}`);
  fireEvent.click(within(head).getByRole("button", { name: copy.findFile }));
  await screen.findByRole("textbox", { name: copy.findFile });
});

it("chv5_every_file_has_a_title_that_folds_it", async () => {
  await landed(() => ({ files: FILES }));
  await showing("crates/a/src/x.rs");

  const title = (path: string) => there(section(path)?.querySelector<HTMLElement>(".file-line"));

  expect(title("crates/a/src/y.rs").getAttribute("aria-expanded")).toBe("true");
  fireEvent.click(title("crates/a/src/y.rs"));
  await waitFor(() => expect(title("crates/a/src/y.rs").getAttribute("aria-expanded")).toBe("false"));
  expect(title("crates/a/src/x.rs").getAttribute("aria-expanded")).toBe("true");
  expect(screen.getAllByRole("button", { name: copy.closeChanges })).toHaveLength(1);
});
