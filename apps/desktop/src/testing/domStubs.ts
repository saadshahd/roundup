import { useBrowserStorage } from "../state/storage";
import { configure, fireEvent } from "@solidjs/testing-library";
import { flush } from "solid-js";
import { afterAll, beforeEach, vi } from "vitest";
import { isFocusFromKeyboard } from "@ui-sdk/core";

useBrowserStorage(window.localStorage);

beforeEach(() => useBrowserStorage(window.localStorage));

const later = window.setTimeout.bind(window);

afterAll(async () => {
  await vi.dynamicImportSettled();
  await new Promise(resolve => later(resolve, 200));
  await vi.dynamicImportSettled();
});

configure({
  asyncUtilTimeout: 10_000,
  defaultIgnore: "script, style, [role=tooltip], [role=tooltip] *, [data-ui-sdk-announcer], [data-ui-sdk-announcer] *",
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

Element.prototype.scrollIntoView ??= () => undefined;

Element.prototype.scrollTo ??= () => undefined;

Document.prototype.elementFromPoint ??= function (this: Document, x: number, y: number) {
  return [...this.querySelectorAll("*")].findLast(element => {
    const box = element.getBoundingClientRect();

    return x >= box.left && x < box.right && y >= box.top && y < box.bottom;
  }) ?? null;
};

globalThis.ResizeObserver ??= class { observe() {} unobserve() {} disconnect() {} };

globalThis.IntersectionObserver ??= class { root = null; rootMargin = "0px"; scrollMargin = "0px"; thresholds = []; observe() {} unobserve() {} disconnect() {} takeRecords() { return []; } };

Element.prototype.checkVisibility ??= function (this: Element) { return this.isConnected; };

Element.prototype.getAnimations ??= () => [];

HTMLElement.prototype.showPopover ??= function (this: HTMLElement) { this.style.display = "block"; };

HTMLElement.prototype.hidePopover ??= function (this: HTMLElement) { this.style.removeProperty("display"); };

isFocusFromKeyboard();

if (!("inert" in HTMLElement.prototype)) Object.defineProperty(HTMLElement.prototype, "inert", { configurable: true, get(this: HTMLElement) { return this.hasAttribute("inert"); }, set(this: HTMLElement, inert: boolean) { this.toggleAttribute("inert", inert); } });

// jsdom refuses to capture the pointer of a synthetic event, which is never an active one.
for (const name of ["setPointerCapture", "releasePointerCapture", "hasPointerCapture"] as const) Reflect.deleteProperty(Element.prototype, name);

const context = Object.assign(Object.create(null), { measureText: () => ({ width: 0 }), clearRect() {}, drawImage() {}, fillRect() {}, putImageData() {}, getImageData: () => ({ data: new Uint8ClampedArray(4) }), createImageData: () => ({ data: new Uint8ClampedArray(4) }) });

HTMLCanvasElement.prototype.getContext = () => context;
