import { cleanup, fireEvent, render, screen, waitFor, within } from "@solidjs/testing-library";
import { createSignal, flush } from "solid-js";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { App } from "../App";
import { queueEntries, type QueueItem } from "../rail/attention";
import { fakeEmulators } from "../terminal/paneHarness";
import { agent, NOW } from "../testing/nodes";
import { NextSlot } from "./NextSlot";
import { copy } from "./copy";
import { openTabs, renderTabs, tab } from "./stripFixture";

type Moved = { element: Element; frames: Keyframe[]; duration: number; easing: string };

const moved: Moved[] = [];

const tokens = { "--duration-key": "150ms", "--duration-reorder": "180ms", "--duration-layout": "200ms", "--duration-press": "100ms", "--duration-tick": "420ms", "--easing-out": "ease-out" };

const place = (element: Element) => Array.from(document.querySelectorAll(".project-tab")).indexOf(element.closest(".project-tab") ?? element) * 100;

beforeEach(() => {
  moved.length = 0;

  for (const [token, value] of Object.entries(tokens)) document.documentElement.style.setProperty(token, value);

  Object.defineProperty(Element.prototype, "animate", {
    configurable: true,
    value(this: Element, frames: Keyframe[], options: KeyframeAnimationOptions) {
      moved.push({ element: this, frames, duration: Number(options.duration), easing: String(options.easing) });

      return { cancel() {}, finished: Promise.resolve() };
    },
  });
  vi.spyOn(Element.prototype, "getBoundingClientRect").mockImplementation(function (this: Element) {
    return new DOMRect(place(this), 0, 100, 28);
  });
  vi.spyOn(HTMLElement.prototype, "offsetLeft", "get").mockImplementation(function (this: HTMLElement) {
    return place(this);
  });
});

afterEach(() => {
  cleanup();
  Reflect.deleteProperty(Element.prototype, "animate");
  vi.restoreAllMocks();
  document.documentElement.removeAttribute("style");
  delete document.documentElement.dataset.input;
  localStorage.clear();
});

const byPointer = (name: string) => {
  fireEvent.pointerDown(tab(name));
  fireEvent.click(tab(name));
  flush();
};

const close = (name: string) => {
  fireEvent.click(tab(name).closest(".project-tab")?.querySelector(".tab-close") ?? document.body);
};

const fills = () => moved.filter(each => each.element.matches(".tab-fill"));

const properties = (each: Moved) => [...new Set(each.frames.flatMap(frame => Object.keys(frame)))].sort();

const timing = (each: Moved) => [properties(each), each.duration, each.easing];

describe("wb6 motion", () => {
  it("wb6_the_fill_slides_from_the_old_tab_by_pointer_and_is_instant_by_key", async () => {
    await openTabs({ a: [], b: [], c: [] });
    fireEvent.click(tab("a"));
    moved.length = 0;

    byPointer("b");
    await waitFor(() => expect(fills()).toHaveLength(1));
    expect(fills().map(timing)).toEqual([[["transform"], 180, "ease-out"]]);
    expect(fills()[0]?.frames[0]).toEqual({ transform: "translateX(-100px) scaleX(1)" });
    expect(fills()[0]?.element.closest(".project-tab")).toBe(tab("b").closest(".project-tab"));

    fireEvent.keyDown(tab("c"), { key: "Enter" });
    fireEvent.click(tab("c"));
    await waitFor(() => expect(tab("c").getAttribute("aria-selected")).toBe("true"));
    expect(fills()).toHaveLength(1);
  });

  it("wb6_a_second_click_starts_the_fill_from_where_it_is_drawn", async () => {
    await openTabs({ a: [], b: [], c: [] });
    fireEvent.click(tab("a"));
    moved.length = 0;

    byPointer("b");
    await waitFor(() => expect(fills()).toHaveLength(1));
    const drawn = fills()[0]?.element;

    vi.mocked(Element.prototype.getBoundingClientRect).mockImplementation(function (this: Element) {
      return new DOMRect(this === drawn ? 40 : place(this), 0, 100, 28);
    });
    byPointer("c");
    await waitFor(() => expect(fills()).toHaveLength(2));
    expect(fills()[1]?.frames[0]).toEqual({ transform: "translateX(-160px) scaleX(1)" });
  });

  it("wb6_closing_a_tab_slides_the_rest_into_the_gap_and_adding_one_fades_it_in", async () => {
    const { app } = await openTabs({ a: [], b: [], c: [] });

    moved.length = 0;
    close("b");
    await waitFor(() => expect(moved.length).toBeGreaterThan(0));
    expect(moved.map(timing)).toEqual(moved.map(() => [["transform"], 200, "ease-out"]));
    expect(moved[0]?.element).toBe(tab("c").closest(".project-tab"));
    expect(moved[0]?.frames[0]).toEqual({ transform: "translateX(100px)" });

    moved.length = 0;
    app.add("/Users/me/d");
    app.nativeOpen({ kind: "project", path: "/Users/me/d" });
    await waitFor(() => expect(moved.map(timing)).toContainEqual([["opacity"], 150, "ease-out"]));
  });

  it("wb6_under_reduced_motion_the_fill_and_the_closing_gap_jump", async () => {
    const { app } = renderTabs({ a: [], b: [], c: [] });

    cleanup();
    render(() => <App app={app} reducedMotion={() => true} clock={() => 0} createEmulator={fakeEmulators().factory} />);
    await waitFor(() => expect(tab("c")).toBeTruthy());
    moved.length = 0;

    byPointer("b");
    await waitFor(() => expect(tab("b").getAttribute("aria-selected")).toBe("true"));
    close("a");
    await waitFor(() => expect(screen.queryByRole("tab", { name: /^a/ })).toBeNull());
    expect(moved.filter(each => properties(each).includes("transform"))).toEqual([]);
  });

  it("wb6_queue_words_come_from_the_side_walked_after_a_pointer_and_not_by_key", async () => {
    const items = queueEntries([{ path: "/p", name: "p", nodes: ["a", "b"].map((id, at) => agent(id, "needs-you", id, { status: { kind: "needs-you", label: id, since: NOW + at, finished: "0" } })), dismissed: () => false }]).filter((entry): entry is QueueItem => entry.kind === "agent");

    const walk = (input: "pointer" | "keyboard") => {
      cleanup();
      moved.length = 0;
      document.documentElement.dataset.input = input;

      const [current, setCurrent] = createSignal(items[0] ?? null);
      const { container } = render(() => <NextSlot queue={items} current={current()} onPick={setCurrent} done={() => undefined} onLater={() => {}} />);

      fireEvent.click(within(container).getByRole("button", { name: copy.nextAsk }));
      flush();

      return moved.flatMap(each => each.element.matches(".next-line") ? [[...timing(each), each.frames[0]]] : []);
    };

    expect(walk("pointer")).toEqual([[["opacity", "transform"], 150, "ease-out", { opacity: 0, transform: "translateX(calc(1 * var(--space-2)))" }]]);
    expect(walk("keyboard")).toEqual([]);
  });
});
