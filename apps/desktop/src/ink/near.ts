import { createSignal } from "solid-js";

export const createNear = (selected: () => boolean = () => false) => {
  const [pointer, setPointer] = createSignal(false, { ownedWrite: true });
  const [focus, setFocus] = createSignal(false, { ownedWrite: true });

  return {
    near: () => pointer() || focus() || selected(),
    handlers: {
      onMouseEnter: () => setPointer(true),
      onMouseLeave: () => setPointer(false),
      onFocusIn: () => setFocus(true),
      onFocusOut: (event: FocusEvent & { currentTarget: HTMLElement }) => {
        const next = event.relatedTarget;

        if (!(next instanceof Node && event.currentTarget.contains(next))) setFocus(false);
      },
    },
  };
};
