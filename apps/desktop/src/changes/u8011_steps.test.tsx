import { fireEvent, waitFor } from "@solidjs/testing-library";
import { expect, it } from "vitest";
import type { ChangedFile } from "@contracts/agent/ChangedFile";
import type { Spot } from "@contracts/agent/Spot";
import { copy } from "./copy";
import { mountControl } from "./harness";
import { openChanges } from "./noteHarness";
import { at, counted, fresh, isOpen, landed, lensNow, marks, moduleKeys, moduleRow, multi, region, scroller, scrolledTo, setUpView, showing, there, treeFocus, written } from "./viewHarness";

setUpView();


const f = (path: string, blob = "one"): ChangedFile => ({ ...counted(path, 1, 1), blob: `${path}@${blob}` });

const THREE = [f("crates/a/src/x.rs"), f("crates/b/src/y.rs"), f("crates/c/src/z.rs")];

const space = (target: Element = region(), shift = false) => fireEvent.keyDown(target, { key: " ", code: "Space", shiftKey: shift });

const sized = (height: number) => {
  Object.defineProperty(there(scroller()), "clientHeight", { configurable: true, value: 100 });
  Object.defineProperty(there(scroller()), "scrollHeight", { configurable: true, value: height });
};

const choose = async (name: string, path: string) => {
  fireEvent.click(moduleRow(name));
  await showing(path);
};

it("u8011a_space_mid_item_scrolls_and_opens_nothing", async () => {
  const { app } = await landed(() => ({ files: THREE }));

  await showing("crates/a/src/x.rs");
  sized(300);
  const reads = app.calls.filter(call => call.method === "agent.compareFile").length;

  space();
  expect(scrolledTo(scroller())).toBe(100);
  space();
  expect(scrolledTo(scroller())).toBe(200);
  isOpen("crates/a/src/x.rs");
  expect(app.calls.filter(call => call.method === "agent.compareFile").length).toBe(reads);
});

it("cvf1d_space_at_an_items_end_opens_the_next_item_and_past_the_list_the_next_lens", async () => {
  await landed(() => ({ files: [...THREE, f("crates/c/tests/t.rs")] }));
  await showing("crates/a/src/x.rs");
  sized(300);
  space();
  space();

  isOpen("crates/a/src/x.rs");
  space();
  await showing("crates/b/src/y.rs");
  await waitFor(() => expect(treeFocus()).toBe("m:crates/b"));
  expect(moduleKeys()).toEqual(["m:crates/a", "m:crates/b", "m:crates/c"]);
  sized(100);
  space();
  await showing("crates/c/src/z.rs");
  sized(100);
  space();
  await waitFor(() => expect(lensNow()).toBe(copy.lenses.logic));
  await showing("crates/a/src/x.rs");
});

it("cvf1d_space_at_the_last_end_changes_nothing", async () => {
  await landed(() => ({ files: THREE }));
  await choose("crates/c", "crates/c/src/z.rs");
  sized(100);
  space();
  space();
  isOpen("crates/c/src/z.rs");
  expect(moduleKeys()).toEqual(["m:crates/a", "m:crates/b", "m:crates/c"]);
});

it("u8011a_shift_space_scrolls_back_and_opens_nothing", async () => {
  await landed(() => ({ files: THREE }));
  await showing("crates/a/src/x.rs");
  sized(300);
  space(region(), true);
  space();
  space(region(), true);
  expect(scrolledTo(scroller())).toBe(0);
  isOpen("crates/a/src/x.rs");
});

it("u8011a_space_in_a_note_field_types_a_space", async () => {
  await landed(() => ({ files: THREE }));
  await showing("crates/a/src/x.rs");
  sized(100);
  const input = document.createElement("textarea");

  region().appendChild(input);
  space(input);
  isOpen("crates/a/src/x.rs");
});

const REPEAT: Spot = { source: { kind: "repeats" }, path: "crates/b/src/y.rs", start: 21, end: 21, other: { path: "crates/c/src/z.rs", start: 1, end: 1 }, stale: false };

const withRepeat = async () => {
  const mounted = await mountControl(() => ({ files: THREE }), fresh());

  mounted.app.handlers["agent.compareFile"] = ({ path }) => multi(path);
  mounted.app.handlers["agent.repeatScan"] = () => ({ spots: [REPEAT], complete: true });
  await openChanges();
  await showing("crates/a/src/x.rs");
  await waitFor(() => expect(moduleRow("crates/b").querySelector(".changes-row-icon")).not.toBeNull());

  return mounted;
};

const dot = () => there(moduleRow("crates/b").querySelector<HTMLElement>(".changes-row-slot"));

it("u8011c_clicking_a_dot_focuses_the_first_flagged_line", async () => {
  await withRepeat();
  fireEvent.click(dot());
  await showing("crates/b/src/y.rs");
  await marks(at("new", 21), "crates/b/src/y.rs");
});

it("u8011c_clicking_the_row_focuses_the_items_top", async () => {
  await withRepeat();
  fireEvent.click(moduleRow("crates/b"));
  await showing("crates/b/src/y.rs");
  await marks(at("new", 1), "crates/b/src/y.rs");
  await waitFor(() => expect(treeFocus()).toBe("m:crates/b"));
});

it("u8011c_clicking_the_dot_of_the_open_item_moves_to_its_flagged_line", async () => {
  const { app } = await withRepeat();

  fireEvent.click(moduleRow("crates/b"));
  await marks(at("new", 1), "crates/b/src/y.rs");
  const reads = app.calls.filter(call => call.method === "agent.compareFile").length;

  fireEvent.click(dot());
  await marks(at("new", 21), "crates/b/src/y.rs");
  expect(app.calls.filter(call => call.method === "agent.compareFile").length).toBe(reads);
  expect(written(scroller()).length).toBeGreaterThan(0);
});
