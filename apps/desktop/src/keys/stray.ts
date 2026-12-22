import { markDeadKey } from "./dead";
import { focusCentre, inCentre, isTextEntry, layerOpen } from "./focus";

const types = (event: KeyboardEvent): boolean => {
  if (event.metaKey || event.ctrlKey || event.altKey || event.isComposing) return false;

  if (event.key === " ") return document.activeElement === document.body;

  return event.key === "Dead" || [...event.key].length === 1;
};

const LISTS = "[role=tree], [role=treegrid], [role=listbox], [role=grid]";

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
