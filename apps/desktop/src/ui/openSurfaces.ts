import { createEffect, createStore, type Accessor } from "solid-js";

const [surfaces, setSurfaces] = createStore({ count: 0 });

export const surfaceOpen = (): boolean => surfaces.count > 0;

export const trackSurface = (open: Accessor<boolean>): void => {
  createEffect(open, (opened) => {
    if (!opened) return;
    setSurfaces((state) => { state.count += 1; });

    return () => setSurfaces((state) => { state.count -= 1; });
  });
};
