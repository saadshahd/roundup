import { useBrowserStorage } from "../state/storage";
import { configure, fireEvent } from "@solidjs/testing-library";
import { flush } from "solid-js";
import { afterAll, beforeEach, vi } from "vitest";
import { isFocusFromKeyboard } from "@ui-sdk/core";

useBrowserStorage(window.localStorage);

beforeEach(() => useBrowserStorage(window.localStorage));

// jsdom has no idle callbacks, so the App's idle work waits on a timer that can fire after jsdom is gone. A page that closes drops its idle work, and so does the end of a test file.
const idle = new Set<number>();

window.requestIdleCallback ??= run => {
  const id = window.setTimeout(() => {
    idle.delete(id);
    run({ didTimeout: false, timeRemaining: () => 0 });
  }, 200);

  idle.add(id);

  return id;
};

const dropIdle = () => {
  for (const id of idle) window.clearTimeout(id);
  idle.clear();
};

// An import that lands after its file ends fails the lane with an Unhandled Error, though every test passed. Loading a module can queue more idle work, so it is dropped again.
afterAll(async () => {
  dropIdle();
  await vi.dynamicImportSettled();
  dropIdle();
});

// A lazily mounted tab (Todos, Progress) on a CPU-starved shard outlasts the 1000 ms default of `waitFor` and `findBy`; the 15 s test timeout decides instead.
configure({
  asyncUtilTimeout: 10_000,
  // ui-sdk keeps a tooltip's text in the page, `hidden` until it opens, and writes each announcement into an empty live region; text queries read what a surface shows, never either.
  defaultIgnore: "script, style, [role=tooltip], [role=tooltip] *, [data-ui-sdk-announcer], [data-ui-sdk-announcer] *",
  // Solid 2 batches a write until `flush`. A browser lands one in a microtask, before the next event arrives and before the next read of its effects, so a test's own write lands before its event and the event's effects land before its next read.
  eventWrapper: dispatch => {
    flush();
    const result: unknown = dispatch();

    flush();

    return result;
  },
});

// SAFETY: Testing Library's `fireEvent` owns one property per event name, the keys of its type.
for (const name of Object.keys(fireEvent) as (keyof typeof fireEvent)[]) {
  const fire = fireEvent[name];

  Object.assign(fireEvent, { [name]: (...args: Parameters<typeof fire>) => { flush();

 return fire(...args); } });
}

// jsdom has no layout, so it has no scrollIntoView; the Rail calls it on a jump.
Element.prototype.scrollIntoView ??= () => undefined;

// Lists scroll to a highlighted row and watch their size; jsdom has neither.
Element.prototype.scrollTo ??= () => undefined;

// jsdom paints no boxes, so it has no element under a point. ui-sdk's resizable handles and the file drop ask; the answer is the last element whose box, as a test gave it, holds the point, and `null` where no test gave one, as a point off the window does in a browser.
Document.prototype.elementFromPoint ??= function (this: Document, x: number, y: number) {
  return [...this.querySelectorAll("*")].findLast(element => {
    const box = element.getBoundingClientRect();

    return x >= box.left && x < box.right && y >= box.top && y < box.bottom;
  }) ?? null;
};

globalThis.ResizeObserver ??= class { observe() {} unobserve() {} disconnect() {} };

// Pierre watches viewport intersections; jsdom never paints an intersecting box.
globalThis.IntersectionObserver ??= class { root = null; rootMargin = "0px"; scrollMargin = "0px"; thresholds = []; observe() {} unobserve() {} disconnect() {} takeRecords() { return []; } };

// The harness also starts the scrollbar tracker here; jsdom paints no boxes and
// cannot adopt the shared styles into its library-owned shadow roots.
// A connected element counts as visible, as a browser reports one with a box.
Element.prototype.checkVisibility ??= function (this: Element) { return this.isConnected; };

// ui-sdk's popups call `getAnimations` to wait out a transition; jsdom has none and nothing animates.
Element.prototype.getAnimations ??= () => [];

// ui-sdk marks a popup `popover="manual"` and shows it in the top layer. jsdom has no top layer and never matches `:popover-open`, so its default sheet hides every `[popover]` and an open popup would vanish from role queries.
// An inline display stands in for the top layer: it is on for as long as the popup is shown, as `:popover-open` would be.
HTMLElement.prototype.showPopover ??= function (this: HTMLElement) { this.style.display = "block"; };

HTMLElement.prototype.hidePopover ??= function (this: HTMLElement) { this.style.removeProperty("display"); };

// ui-sdk reads the last input modality from document listeners it installs on first use; a test that presses Tab before any popup has asked would be read as pointer input.
isFocusFromKeyboard();

// jsdom has no `inert` property. A browser reflects the attribute through it, and ui-sdk's exit writes it.
if (!("inert" in HTMLElement.prototype)) Object.defineProperty(HTMLElement.prototype, "inert", { configurable: true, get(this: HTMLElement) { return this.hasAttribute("inert"); }, set(this: HTMLElement, inert: boolean) { this.toggleAttribute("inert", inert); } });

ShadowRoot.prototype.adoptedStyleSheets ??= [];

CSSStyleSheet.prototype.replaceSync ??= () => undefined;

// xterm 6.1 builds its image canvas on open; jsdom has no canvas, so `getContext` answers null and xterm throws.
const context = Object.assign(Object.create(null), { measureText: () => ({ width: 0 }), clearRect() {}, drawImage() {}, fillRect() {}, putImageData() {}, getImageData: () => ({ data: new Uint8ClampedArray(4) }), createImageData: () => ({ data: new Uint8ClampedArray(4) }) });

HTMLCanvasElement.prototype.getContext = () => context;
