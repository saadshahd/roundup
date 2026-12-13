import { createEffect, createSignal, type Accessor } from "solid-js";

const [count, setCount] = createSignal(0);

export const surfaceOpen = (): boolean => count() > 0;

export const trackSurface = (open: Accessor<boolean>): void => {
  createEffect(open, (opened) => {
    if (!opened) return;
    setCount((value) => value + 1);

    return () => setCount((value) => value - 1);
  });
};
