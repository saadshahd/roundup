import { cleanup, fireEvent, screen, waitFor } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import { agent, mode, node, workstream } from "../testing/nodes";
import { saveViewer } from "../resize/viewer";
import { mountRail, railCallsTo, settled } from "./railFixture";

afterEach(() => { cleanup(); localStorage.clear(); saveViewer({ later: false }); });

const tree = () => [
  workstream("plain", { order: 0 }),
  node("plain-child", { parent: "plain" }),
  node("root", { order: 1 }),
  mode("mode", "Do work", { order: 2 }),
  node("mode-child", { parent: "mode" }),
  agent("parked", "done", "", { order: 3, later: true }),
];

const present = <T,>(found: T | null): T => {
  if (found === null) throw new Error("missing element");

  return found;
};

const row = (id: string) => {
  const found = document.querySelector<HTMLElement>(`.rail-row[data-id="${id}"]`);

  if (!found) throw new Error(`no row ${id}`);

  return found;
};

const press = async (from: HTMLElement, key: string) => {
  from.focus();
  fireEvent.keyDown(from, { key, code: key });
  await settled();
};

it("rmf1_modes_sits_outside_the_scroll_above_later_and_vanishes_when_empty", async () => {
  await mountRail(tree());
  const modes = present(document.querySelector<HTMLElement>(".rail-modes-mount"));

  expect(modes.closest(".rail-scroll")).toBeNull();
  expect(modes.querySelectorAll(".section-head")).toHaveLength(1);
  expect(modes.nextElementSibling?.classList.contains("rail-later-mount")).toBe(true);
  expect(modes.getAttribute("role")).toBe("tree");
  expect(document.querySelectorAll(".rail-scroll .section-head")).toHaveLength(2);

  const rows = tree().filter(each => each.id !== "mode" && each.id !== "mode-child");
  cleanup();
  await mountRail(rows);
  const empty = present(document.querySelector<HTMLElement>(".rail-modes-mount"));

  expect(empty.getAttribute("role")).toBeNull();
  expect(empty.childElementCount).toBe(0);
  expect(empty.querySelector(".section-head")).toBeNull();
});

it("rmf2_one_order_draws_the_sections_and_walks_the_keyboard_tree", async () => {
  await mountRail(tree());
  const heads = [...document.querySelectorAll<HTMLElement>(".section-head")].map(head => head.textContent?.trim());

  expect(heads.slice(0, 3)).toEqual(["WORKSTREAMS", "AGENTS", "MODES"]);
  expect([...document.querySelectorAll<HTMLElement>(".rail-row[data-id]")].map(each => each.dataset.id))
    .toEqual(["plain", "plain-child", "root", "mode", "mode-child"]);

  const modesHead = present(document.querySelector<HTMLElement>(".rail-modes-mount .section-head"));
  await press(row("root"), "ArrowDown");
  expect(document.activeElement).toBe(modesHead);
  await press(modesHead, "ArrowDown");
  expect(document.activeElement).toBe(row("mode"));
  await press(row("mode"), "ArrowUp");
  expect(document.activeElement).toBe(modesHead);
  await press(modesHead, "ArrowUp");
  expect(document.activeElement).toBe(row("root"));
});

it("rmf5_rows_in_modes_click_rename_select_and_move_as_before", async () => {
  const { app, rail } = await mountRail(tree());

  fireEvent.click(row("mode-child"));
  await settled();
  expect(rail.selected()).toContain("mode-child");

  fireEvent.contextMenu(row("mode-child"), { clientX: 1, clientY: 1 });
  await app.pickMenu("Rename");
  const field = await screen.findByRole<HTMLInputElement>("textbox", { name: "Name" });
  app.handlers["rail.rename"] = () => node("mode-child", { parent: "mode", name: "renamed" });
  fireEvent.input(field, { target: { value: "renamed" } });
  fireEvent.keyDown(field, { key: "Enter" });
  await waitFor(() => expect(railCallsTo(app, "rail.rename")).toEqual([{ id: "mode-child", name: "renamed" }]));
});
