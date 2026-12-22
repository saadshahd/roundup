import { cleanup, fireEvent, render, waitFor, within } from "@solidjs/testing-library";
import { flush } from "solid-js";
import { afterEach, expect, it } from "vitest";
import { agent, door, workstream } from "../testing/nodes";
import { ConnectedProjectContext } from "../state/connectedProject";
import { mountRail } from "./railFixture";
import { copy } from "./copy";
import { RailStrip } from "./RailStrip";

afterEach(cleanup);

const TREE = [
  door("ship", "error", "failed", { workstream_state: "error", order: 0 }),
  agent("ship-a", "needs-you", "asks", { parent: "ship", order: 0 }),
  agent("ship-b", "error", "failed", { parent: "ship", order: 1 }),
  agent("ship-c", "working", "typing", { parent: "ship", order: 2 }),
  workstream("calm", { order: 1 }),
  agent("calm-a", "working", "typing", { parent: "calm", order: 0 }),
  agent("loose", "needs-you", "asks", { order: 2 }),
];

const mountBoth = async (tree = TREE) => {
  const mounted = await mountRail(tree);

  render(() => <ConnectedProjectContext value={mounted.connected}><RailStrip /></ConnectedProjectContext>);

  return { ...mounted, strip: document.querySelector<HTMLElement>(".rail-strip")! };
};

const mark = (strip: HTMLElement, id: string) => strip.querySelector<HTMLElement>(`[role=treeitem][data-id="${id}"]`)!;

const railRow = (id: string) => document.querySelector<HTMLElement>(`.rail-row[data-id="${id}"]`)!;

it("u6228_a_mark_rolls_up_the_state_its_rail_row_shows", async () => {
  const { strip, rail } = await mountBoth();

  await waitFor(() => expect(strip.querySelectorAll("[role=treeitem][data-id]")).toHaveLength(2));

  for (const id of ["ship", "calm"]) rail.toggleCollapsed(id);
  flush();

  for (const id of ["ship", "calm"]) expect(mark(strip, id).dataset.kind, id).toBe(railRow(id).dataset.kind);

  expect(mark(strip, "ship").dataset.kind).toBe("error");
  expect(mark(strip, "ship").getAttribute("aria-label")).toBe(copy.markName("ship", "Error", 1, false));
  expect(mark(strip, "calm").getAttribute("aria-label")).toBe(copy.markName("calm", "Working", 0, false));
});

it("u6228_a_mark_selects_its_door", async () => {
  const { strip, rail } = await mountBoth();

  fireEvent.click(await within(strip).findByRole("treeitem", { name: /^calm/ }));

  await waitFor(() => expect(rail.selected()).toBe("calm"));
  await waitFor(() => expect(mark(strip, "calm").getAttribute("aria-selected")).toBe("true"));
});

it("u6228_arrow_keys_walk_the_marks_by_name", async () => {
  const { strip } = await mountBoth();
  const first = await within(strip).findByRole("treeitem", { name: /^ship/ });

  first.focus();
  fireEvent.keyDown(first, { key: "ArrowDown" });

  await waitFor(() => expect(document.activeElement).toBe(mark(strip, "calm")));
});

it("u6228_the_add_control_stays_on_the_strip", async () => {
  const { strip } = await mountBoth([]);

  expect(within(strip).queryAllByRole("treeitem")).toHaveLength(0);
  expect(strip.querySelector(".rail-strip-add")).not.toBeNull();
});

it("u6228f_the_rail_has_no_head_and_the_strip_no_expand_button", async () => {
  const { strip } = await mountBoth();

  expect(document.querySelector(".rail-head")).toBeNull();
  expect(within(strip).queryAllByRole("button").map(button => button.getAttribute("aria-label"))).toEqual([copy.addWorkstreamWord.trim()]);
});
