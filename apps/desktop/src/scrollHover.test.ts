import { expect, it, vi } from "vitest";
import { trackScrollbars } from "./scrollHover";
import { loadScrollbars } from "./app/idleChunks";
import { appLog } from "./app/log";

const frame = () => new Promise<void>((resolve) => requestAnimationFrame(() => resolve()));

it("u3800g_scroll_hover_marks_new_areas", async () => {
  trackScrollbars(document);
  expect(document.documentElement.hasAttribute("data-scrollbars")).toBe(true);

  const area = document.body.appendChild(document.createElement("div"));

  area.style.overflowY = "auto";
  area.style.height = "20px";
  area.append(document.createElement("div"));
  await frame();
  await frame();

  expect(area.parentElement?.querySelector(".scrollbar-slot")).not.toBeNull();
  area.remove();
});

it("u3530b_the_first_scroll_keeps_the_caret_of_the_text_inside", async () => {
  const area = document.body.appendChild(document.createElement("section")).appendChild(document.createElement("div"));
  const text = area.appendChild(document.createElement("p"));

  area.style.overflowY = "auto";
  area.contentEditable = "true";
  text.textContent = "words";
  trackScrollbars(document);
  await frame();
  await frame();
  getSelection()?.collapse(text.firstChild, 3);
  area.dispatchEvent(new Event("scroll"));
  expect([getSelection()?.anchorNode, getSelection()?.anchorOffset]).toEqual([text.firstChild, 3]);
  area.parentElement?.remove();
});

it("u3530b_a_list_builds_its_bar_at_the_first_scroll", async () => {
  const area = document.body.appendChild(document.createElement("section")).appendChild(document.createElement("div"));

  area.style.overflowY = "auto";
  area.setAttribute("role", "listbox");
  area.append(document.createElement("div"));
  trackScrollbars(document);
  await frame();
  await frame();
  const bar = () => area.parentElement?.querySelector(".scrollbar-slot > .os-scrollbar");

  expect(area.parentElement?.querySelector(".scrollbar-slot")).not.toBeNull();
  expect(bar()).toBeNull();
  area.dispatchEvent(new Event("scroll"));
  expect(bar()).not.toBeNull();
  area.parentElement?.remove();
});

const spyLayout = () => {
  const proto = Element.prototype;

  const spies = [
    vi.spyOn(proto, "getBoundingClientRect"),
    vi.spyOn(proto, "checkVisibility"),
    vi.spyOn(proto, "clientWidth", "get"),
    vi.spyOn(proto, "clientHeight", "get"),
  ];

  const style = vi.spyOn(window, "getComputedStyle");

  return (element: Element) => spies.filter((spy) => spy.mock.contexts.includes(element)).length + style.mock.calls.filter(([target]) => target === element).length;
};

it("u8893a_unrelated_mutations_read_no_geometry_of_a_tracked_area", async () => {
  const tracked = document.body.appendChild(document.createElement("section"));
  const area = tracked.appendChild(document.createElement("div"));
  const other = document.body.appendChild(document.createElement("section"));

  area.style.overflowY = "auto";
  area.style.height = "20px";
  area.append(document.createElement("div"));
  trackScrollbars(document);
  await frame();
  await frame();

  const reads = spyLayout();

  for (let i = 0; i < 100; i++) other.append(document.createElement("span"));
  await frame();
  await frame();

  expect(reads(area)).toBe(0);
});

it("u8893a_a_change_beside_a_tracked_area_places_it_again", async () => {
  const tracked = document.body.appendChild(document.createElement("section"));
  const area = tracked.appendChild(document.createElement("div"));

  area.style.overflowY = "auto";
  area.style.height = "20px";
  area.append(document.createElement("div"));
  trackScrollbars(document);
  await frame();
  await frame();

  const reads = spyLayout();

  tracked.prepend(document.createElement("header"));
  await frame();
  await frame();

  expect(reads(area)).toBeGreaterThan(0);
});

it("u11705a_a_failed_scroll_bar_load_sets_data_scrollbars_and_logs", async () => {
  document.documentElement.removeAttribute("data-scrollbars");
  const write = vi.spyOn(appLog, "write").mockImplementation(() => undefined);

  loadScrollbars((run) => run(), () => Promise.reject(new Error("chunk gone")));
  await Promise.resolve();
  await Promise.resolve();

  expect(document.documentElement.hasAttribute("data-scrollbars")).toBe(true);
  expect(write).toHaveBeenCalledTimes(1);
  write.mockRestore();
});

it("u11705a_a_loaded_scroll_bar_library_logs_nothing", async () => {
  document.documentElement.removeAttribute("data-scrollbars");
  const write = vi.spyOn(appLog, "write").mockImplementation(() => undefined);

  loadScrollbars((run) => run(), () => Promise.resolve({ trackScrollbars: () => undefined }));
  await Promise.resolve();
  await Promise.resolve();

  expect(document.documentElement.hasAttribute("data-scrollbars")).toBe(false);
  expect(write).not.toHaveBeenCalled();
  write.mockRestore();
});

it("u8893a_areas_mounted_together_are_all_measured_before_any_bar_moves", async () => {
  const parent = document.body.appendChild(document.createElement("section"));

  const areas = [0, 1].map(() => {
    const area = document.createElement("div");

    area.style.overflowY = "auto";
    area.append(document.createElement("div"));

    return area;
  });

  const order: string[] = [];

  vi.restoreAllMocks();
  trackScrollbars(document);
  vi.spyOn(Element.prototype, "clientWidth", "get").mockReturnValue(100);
  vi.spyOn(Element.prototype, "clientHeight", "get").mockReturnValue(20);
  Object.defineProperty(HTMLElement.prototype, "checkVisibility", { configurable: true, value: () => true });

  const rect = Element.prototype.getBoundingClientRect;
  const write = CSSStyleDeclaration.prototype.setProperty;

  vi.spyOn(Element.prototype, "getBoundingClientRect").mockImplementation(function (this: Element) {
    if (areas.some((area) => area === this)) order.push("measure");

    return rect.call(this);
  });
  vi.spyOn(CSSStyleDeclaration.prototype, "setProperty").mockImplementation(function (this: CSSStyleDeclaration, ...args) {
    if (args[0] === "width" && args[1] === "100px") order.push("move");

    write.apply(this, args);
  });

  const wrapper = document.createElement("div");

  wrapper.append(...areas);
  parent.append(wrapper);
  await frame();
  await frame();

  expect(order.slice(0, 4)).toEqual(["measure", "measure", "move", "move"]);
  Reflect.deleteProperty(HTMLElement.prototype, "checkVisibility");
  vi.restoreAllMocks();
  parent.remove();
});
