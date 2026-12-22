import { createContext, createSignal, onCleanup, type Accessor } from "solid-js";

export const ReducedMotionContext = createContext<Accessor<boolean> | null>(null);

type Change = { matches: boolean };

export type MediaQuery = {
  matches: boolean;
  addEventListener(type: "change", listener: (change: Change) => void): void;
  removeEventListener(type: "change", listener: (change: Change) => void): void;
};

export const createReducedMotion = (matchMedia: (query: string) => MediaQuery): Accessor<boolean> => {
  const query = matchMedia("(prefers-reduced-motion: reduce)");
  const [reduced, setReduced] = createSignal(query.matches);
  const follow = (change: Change) => setReduced(change.matches);

  query.addEventListener("change", follow);
  onCleanup(() => query.removeEventListener("change", follow));

  return reduced;
};
