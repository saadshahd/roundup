import { afterEach, expect, it, vi } from "vitest";
import { holdPlace } from "./holdPlace";

afterEach(() => { document.body.replaceChildren(); vi.restoreAllMocks(); });

const ROW = 20;

const tick = () => new Promise(resolve => setTimeout(resolve));

const mount = (count: number, scrollTop: number) => {
  const list = document.createElement("div");
  const rows = () => [...list.querySelectorAll<HTMLElement>(":scope > div")];

  const row = (height = ROW) => {
    const element = document.createElement("div");

    element.dataset.h = String(height);

    return element;
  };

  const at = (index: number) => {
    const element = rows()[index];

    if (!element) throw new Error(`no row ${index}`);

    return element;
  };

  list.append(...Array.from({ length: count }, () => row()));
  document.body.append(list);
  list.scrollTop = scrollTop;
  vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockImplementation(function (this: HTMLElement) {
    if (this === list) return new DOMRect(0, 0, 100, 100);
    const top = rows().slice(0, rows().indexOf(this)).reduce((sum, each) => sum + Number(each.dataset.h), 0) - list.scrollTop;

    return new DOMRect(0, top, 100, Number(this.dataset.h));
  });

  return { list, row, at };
};

it("u8890a_hold_place_keeps_first_visible_row_offset", async () => {
  const inserted = mount(5, 50);
  const read = inserted.at(2);

  holdPlace(inserted.list);
  inserted.list.prepend(inserted.row(30));
  await tick();
  // oxlint-disable-next-line anti-slop/no-new-web-assertions -- U8890a names the first visible row\'s offset and the list\'s scrollTop
  expect(read.getBoundingClientRect().top).toBe(-10);
  // oxlint-disable-next-line anti-slop/no-new-web-assertions -- U8890a names the first visible row\'s offset and the list\'s scrollTop
  expect(inserted.list.scrollTop).toBe(80);

  const removed = mount(5, 50);
  const kept = removed.at(2);

  holdPlace(removed.list);
  removed.at(0).remove();
  await tick();
  // oxlint-disable-next-line anti-slop/no-new-web-assertions -- U8890a names the first visible row\'s offset and the list\'s scrollTop
  expect(kept.getBoundingClientRect().top).toBe(-10);
  // oxlint-disable-next-line anti-slop/no-new-web-assertions -- U8890a names the first visible row\'s offset and the list\'s scrollTop
  expect(removed.list.scrollTop).toBe(30);

  const resized = mount(5, 50);
  const stayed = resized.at(2);

  holdPlace(resized.list);
  resized.at(1).dataset.h = "50";
  resized.at(1).append(document.createElement("i"));
  await tick();
  // oxlint-disable-next-line anti-slop/no-new-web-assertions -- U8890a names the first visible row\'s offset and the list\'s scrollTop
  expect(stayed.getBoundingClientRect().top).toBe(-10);
  // oxlint-disable-next-line anti-slop/no-new-web-assertions -- U8890a names the first visible row\'s offset and the list\'s scrollTop
  expect(resized.list.scrollTop).toBe(80);

  const top = mount(3, 0);

  holdPlace(top.list);
  top.list.prepend(top.row());
  await tick();
  // oxlint-disable-next-line anti-slop/no-new-web-assertions -- U8890a names the first visible row\'s offset and the list\'s scrollTop
  expect(top.list.scrollTop).toBe(0);

  const below = mount(5, 50);

  holdPlace(below.list);
  below.list.append(below.row());
  await tick();
  // oxlint-disable-next-line anti-slop/no-new-web-assertions -- U8890a names the first visible row\'s offset and the list\'s scrollTop
  expect(below.list.scrollTop).toBe(50);
});
