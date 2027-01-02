import { cleanup, fireEvent } from "@solidjs/testing-library";
import { flush } from "solid-js";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { mountBubbles } from "./bubblesFixture";
import { placesStorage } from "./places";

let width = 1200;

let height = 800;

beforeEach(() => {
  sessionStorage.clear();
  localStorage.clear();
  width = 1200;
  height = 800;
  vi.stubGlobal("ResizeObserver", class {
    observe() {}
    unobserve() {}
    disconnect() {}
  });
  vi.spyOn(Element.prototype, "getBoundingClientRect").mockImplementation(function (this: Element) {
    return this.matches(".bubbles, .centre-stack") ? new DOMRect(0, 0, width, height) : new DOMRect();
  });
});

afterEach(() => { cleanup(); vi.restoreAllMocks(); vi.unstubAllGlobals(); });

const chosen = { x: 300, y: 100, w: 640, h: 600, min: false };

const found = (selector: string): HTMLElement => {
  const element = document.querySelector<HTMLElement>(selector);

  if (element === null) throw new Error(`nothing matches ${selector}`);

  return element;
};

const shown = () => {
  const { left, top, width, height } = found('.bubble[data-bubble="2"]').style;

  return { left, top, width, height };
};

const tab = () => fireEvent.click(found('button.terminal-tab[data-bubble="2"]'));

const resize = (w: number, h: number) => {
  width = w;
  height = h;
  window.dispatchEvent(new Event("resize"));
  flush();
};

const cycle = () => { tab(); flush(); tab(); flush(); };

const first = { left: "300px", top: "100px", width: "640px", height: "600px" };

it("u164_minimise_and_restore_keeps_the_chosen_place_after_the_pane_shrank_and_grew", async () => {
  placesStorage("/p").write({ "2": chosen });
  await mountBubbles("w");

  cycle();
  cycle();
  expect(shown()).toEqual(first);

  tab();
  resize(480, 500);
  tab();
  flush();
  expect(shown()).toEqual({ left: "0px", top: "0px", width: "480px", height: "500px" });

  fireEvent.pointerDown(document.body, { button: 0 });
  flush();
  tab();
  resize(1200, 800);
  tab();
  flush();
  cycle();
  tab();
  flush();
  expect(shown()).toEqual(first);
  expect(placesStorage("/p").read()["2"]).toEqual(chosen);
});
