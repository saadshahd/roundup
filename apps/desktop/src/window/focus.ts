import { createEventSignal, makeEventListener } from "@solid-primitives/event-listener";
import { createSignal } from "solid-js";

type WindowFocus = "blurred" | "focused" | "menu";

export const createPageVisible = () => {
  const changed = createEventSignal(document, "visibilitychange");

  return () => {
    changed();

    return document.visibilityState !== "hidden";
  };
};

export const createWindowFocus = () => {
  const [focus, setFocus] = createSignal<WindowFocus>(document.hasFocus() ? "focused" : "blurred");
  const [menuFocus, setMenuFocus] = createSignal<Element | null>(null, { ownedWrite: true });
  const interact = () => { if (document.hasFocus()) setFocus("focused"); };

  makeEventListener(window, "focus", () => setFocus(previous => previous === "menu" ? previous : "focused"));
  makeEventListener(window, "blur", () => setFocus("blurred"));
  makeEventListener(window, "click", interact);
  makeEventListener(window, "keydown", interact);
  makeEventListener(document, "focusin", () => setMenuFocus(document.activeElement));

  return {
    focus,
    setFocus,
    menuFocus,
    visible: createPageVisible(),
  };
};
