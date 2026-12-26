import { cleanup, fireEvent, waitFor } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import { agent, workstream } from "../testing/nodes";
import { cases, target } from "../shelf/u3789RowsHarness";
import { itemOf, mountRail } from "./railFixture";
import { copy } from "./copy";

afterEach(cleanup);

const SLOTS = ["report", "todos", "changes", "pr", "restart", "run", "more"];

const slotsOf = (row: HTMLElement) => [...row.querySelectorAll<HTMLElement>(".action-slot")].map(slot => slot.dataset.slot);

it("u7488a_each_action_renders_in_its_own_slot", async () => {
  await mountRail([
    agent("a", "working", "go", { name: "alpha", order: 0 }),
    agent("b", "done", "ok", { name: "beta", order: 1 }),
  ]);
  const row = itemOf("alpha");

  for (const name of SLOTS) expect(row.querySelectorAll(`.action-slot[data-slot="${name}"]`)).toHaveLength(1);

  expect(row.querySelector(`button[aria-label="${copy.stop}"]`)?.parentElement?.dataset.slot).toBe("run");

  for (const slot of row.querySelectorAll<HTMLElement>('.action-slot[data-slot="todos"], .action-slot[data-slot="changes"]')) expect(slot.children).toHaveLength(0);
});

it("u7488a_slots_keep_one_order", async () => {
  await mountRail([workstream("w", { name: "ws" }), agent("a", "working", "go", { name: "alpha" })]);

  for (const name of ["alpha"]) expect(slotsOf(itemOf(name))).toEqual(SLOTS);
});

it("u7488b_hover_and_focus_reveal_and_selection_reveals_off_the_rail", async () => {
  for (const kind of cases) {
    const { row, view } = await target(kind);
    const root = row.closest<HTMLElement>(".rail-row, .shelf-row");

    if (root === null) throw new Error("no row");


    expect(root.dataset.reveal).toBeUndefined();
    fireEvent.pointerEnter(root);
    await waitFor(() => expect(root.dataset.reveal).toBe("shown"));
    fireEvent.pointerLeave(root);
    await waitFor(() => expect(root.dataset.reveal).toBeUndefined());
    fireEvent.keyDown(document, { key: "Tab" });
    row.focus();
    fireEvent.focusIn(row);
    await waitFor(() => expect(root.dataset.reveal).toBe("shown"));
    fireEvent.focusOut(row, { relatedTarget: document.body });
    await waitFor(() => expect(root.dataset.reveal).toBeUndefined());
    fireEvent.click(row, root.classList.contains("shelf-row") ? { shiftKey: true } : {});

    if (root.classList.contains("rail-row")) expect(root.dataset.reveal).toBeUndefined();
    else await waitFor(() => expect(root.dataset.reveal).toBe("shown"));
    view.unmount();
    cleanup();
  }
});

it("u7488a_changes_slot_is_outside_the_hover_reveal", async () => {
  await mountRail([agent("a", "working", "go", { name: "alpha" })]);

  expect(itemOf("alpha").querySelector('[data-slot="changes"]')?.closest(".row-controls")).toBeNull();
});
