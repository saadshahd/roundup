import { markDeadKey } from "./dead";
import { focusCentre, inCentre, isTextEntry, layerOpen } from "./focus";

/** On a control, Space presses it. */
const types = (event: KeyboardEvent): boolean => {
  if (event.metaKey || event.ctrlKey || event.altKey || event.isComposing) return false;

  if (event.key === " ") return document.activeElement === document.body;

  return event.key === "Dead" || [...event.key].length === 1;
};

/** Rows a letter must never find: the library behind the Rail has no switch to turn its type-to-find off. */
const LISTS = "[role=tree], [role=treegrid], [role=listbox], [role=grid]";

/** Focus moves during `keydown`, so the browser delivers the key itself and IME and dead keys arrive whole; the key is never re-sent.
 * No later listener sees the press: a tree row's own handler would cancel it before the browser delivers it. */
export const strayKey = (event: KeyboardEvent, modal: boolean): void => {
  if (modal || !types(event) || !(event.target instanceof Element) || isTextEntry(event.target) || inCentre(event.target) || layerOpen()) return;

  markDeadKey(event);
  const to = focusCentre();

  if (!to) {
    if (event.target.closest(LISTS)) event.stopImmediatePropagation();

    return;
  }

  event.stopImmediatePropagation();

  if (to.waiting) event.preventDefault();
};
