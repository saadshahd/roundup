import { describe, expect, it } from "vitest";
import { DragDropManager } from "@dnd-kit/dom";
import { Sortable } from "@dnd-kit/dom/sortable";
import { fixedSlots } from "./fixedSlots";

const scroller = (top: number) => {
  const element = document.createElement("div");

  element.style.overflowY = "auto";
  Object.defineProperty(element, "scrollHeight", { value: 500 });
  Object.defineProperty(element, "clientHeight", { value: 100 });
  element.scrollTop = top;
  element.getBoundingClientRect = () => new DOMRect(0, 0, 100, 100);

  return element;
};

const row = (parent: Element, id: string, index: number) => {
  const element = document.createElement("div");

  element.getBoundingClientRect = () => new DOMRect(0, index * 20, 100, 20);
  parent.append(element);

  return { id, index, element };
};

describe("rmf6", () => {
  it("rmf6_autoscrolling_the_modes_area_keeps_slot_starts_current", async () => {
    const modes = scroller(0);
    const tree = scroller(0);
    const list = document.createElement("div");

    list.append(modes, tree);
    document.body.append(list);
    const manager = new DragDropManager();
    const sorted = [row(modes, "a", 0), row(modes, "b", 1), row(tree, "c", 2)].map((r) => new Sortable(r, manager));
    await new Promise((resolve) => setTimeout(resolve, 0));
    const slots = fixedSlots("y", element => list.contains(element), false);
    const stop = slots.begin(sorted[0]?.draggable ?? null, { x: 10, y: 10 }, { x: 10, y: 10 }, () => undefined);
    const at = () => [0, 1, 2].map((to) => slots.startAt(0, to));
    const before = at();

    modes.scrollTop = 30;
    const moved = at();

    expect(moved).toEqual(before.map((start, to) => (to < 2 ? (start ?? 0) - 30 : start)));

    tree.scrollTop = 10;

    expect(at()).toEqual(before.map((start, to) => (to < 2 ? (start ?? 0) - 30 : (start ?? 0) - 10)));
    stop();
  });
});
