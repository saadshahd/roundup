import { fireEvent, screen, waitFor, within } from "@solidjs/testing-library";
import { expect, it } from "vitest";
import { copy } from "./copy";
import { chooseLens, counted, landed, lensGroup, moduleKeys, press, region, setUpView, showing, tabNamed } from "./viewHarness";

setUpView();


const FILES = [
  counted("crates/a/src/x.rs", 5, 1),
  counted("crates/b/src/y.rs", 7, 4),
  counted("crates/c/tests/z.rs", 2, 2),
  { ...counted("crates/d/src/w.rs", 0, 0), counts: null },
];

const map = () => within(screen.getByRole("group", { name: copy.changeMap }));

const blocks = () => map().getAllByRole("button", { hidden: true });

const block = (name: string) => blocks().find(each => (each.getAttribute("aria-label") ?? "").split(",")[0] === name);

it("u8012a_the_map_holds_one_block_per_item_in_list_order", async () => {
  await landed(() => ({ files: FILES }));
  await waitFor(() => expect(blocks().length).toBe(4));
  expect(blocks().map(each => each.getAttribute("aria-label")?.split(",")[0])).toEqual(moduleKeys().map(key => key?.slice(2)));
});

it("u8012a_a_click_on_a_block_opens_its_item", async () => {
  await landed(() => ({ files: FILES }));
  await showing("crates/a/src/x.rs");
  fireEvent.click(there("crates/c"));
  await showing("crates/c/tests/z.rs");
  await waitFor(() => expect(document.activeElement?.closest("[data-row]")?.getAttribute("data-key")).toBe("m:crates/c"));
  fireEvent.click(there("crates/c"));
  await showing("crates/c/tests/z.rs");
  expect(there("crates/c").getAttribute("aria-current")).toBe("true");
});

const there = (name: string) => {
  const found = block(name);

  if (!found) throw new Error(name);

  return found;
};

it("u8012a_a_blocks_name_says_the_item_and_its_size", async () => {
  await landed(() => ({ files: FILES }));
  await showing("crates/a/src/x.rs");
  expect(there("crates/a").getAttribute("aria-label")).toBe(copy.mapBlock("crates/a", `${copy.addedLines(5)} ${copy.removedLines(1)}`));
  expect(there("crates/a").getAttribute("aria-current")).toBe("true");
  expect(there("crates/d").getAttribute("aria-label")).toBe(copy.mapBlock("crates/d", ""));
});

it("u8012b_each_lens_has_its_own_blocks", async () => {
  await landed(() => ({ files: FILES }));
  await showing("crates/a/src/x.rs");
  await chooseLens(copy.lenses.tests);
  await waitFor(() => expect(blocks().length).toBe(Number(lensGroup().getByRole("radio", { name: tabNamed(copy.lenses.tests) }).getAttribute("aria-label")?.split(" ").at(-1))));
  expect(blocks().length).toBeLessThan(4);
});
