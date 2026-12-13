import { createSignal } from "solid-js";

export const createRowReveal = (selected: () => boolean) => {
  const [hovered, setHovered] = createSignal(false);
  const [focused, setFocused] = createSignal(false);

  return {
    get "data-reveal"() { return hovered() || focused() || selected() ? "shown" as const : undefined; },
    onPointerEnter: () => setHovered(true),
    onPointerLeave: () => setHovered(false),
    onFocusIn: () => setFocused(true),
    onFocusOut: (event: FocusEvent) => {
      if (!(event.relatedTarget instanceof Node && event.currentTarget instanceof Node && event.currentTarget.contains(event.relatedTarget))) setFocused(false);
    },
  };
};
