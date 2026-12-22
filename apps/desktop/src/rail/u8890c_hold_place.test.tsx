import { cleanup, waitFor } from "@solidjs/testing-library";
import { afterEach, expect, it, vi } from "vitest";
import { agent } from "../testing/nodes";
import { mountRail, rowOf } from "./railFixture";

afterEach(() => { cleanup(); vi.restoreAllMocks(); });

const ROW = 24;

it("u8890c_rail_row_above_read_line_holds_place", async () => {
  let tree = Array.from({ length: 40 }, (_, index) => agent(`a${String(index).padStart(2, "0")}`, "idle", "ready"));
  const { app } = await mountRail(tree);
  const scroller = document.querySelector<HTMLElement>(".rail-scroll");

  if (!scroller) throw new Error("the Rail has no scroller");
  const items = () => [...document.querySelectorAll<HTMLElement>("[role=treeitem][data-id]")];
  const box = (top: number, height: number) => ({ top, bottom: top + height, height, left: 0, right: 100, width: 100 });

  vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockImplementation(function (this: HTMLElement) {
    const list = items();
    const owner = list.find(item => item === this || item.contains(this));

    if (this === scroller) return { ...box(0, 10 * ROW), x: 0, y: 0, toJSON: () => ({}) };
    const rect = owner ? box(list.indexOf(owner) * ROW - scroller.scrollTop, ROW) : list.some(item => this.contains(item)) ? box(-scroller.scrollTop, list.length * ROW) : box(0, 0);

    return { ...rect, x: rect.left, y: rect.top, toJSON: () => ({}) };
  });

  const next = async (name: string, order: number) => {
    tree = [agent(name, "idle", "ready", { name, order }), ...tree];
    app.emit({ actor: { kind: "user", id: "you", parent: null }, name: "rail.changed" });
    await waitFor(() => expect(items().some(item => item.textContent?.includes(name))).toBe(true));
  };

  app.handlers["rail.tree"] = () => tree;

  await next("new0", -1);
  // oxlint-disable-next-line anti-slop/no-new-web-assertions -- U8890c names the Rail's scroll offset
  expect(scroller.scrollTop).toBe(0);
  // oxlint-disable-next-line anti-slop/no-new-web-assertions -- U8890c names the new row as the first shown
  expect(items()[0]?.textContent).toContain("new0");

  scroller.scrollTop = 10 * ROW;
  scroller.dispatchEvent(new Event("scroll"));
  const read = rowOf("a10");
  const offset = read.getBoundingClientRect().top;

  await next("new1", -2);
  // oxlint-disable-next-line anti-slop/no-new-web-assertions -- U8890c names the Rail's scroll offset
  await waitFor(() => expect(scroller.scrollTop).toBe(11 * ROW));
  // oxlint-disable-next-line anti-slop/no-new-web-assertions -- U8890c names the Rail's scroll offset
  expect(read.getBoundingClientRect().top).toBe(offset);
});
