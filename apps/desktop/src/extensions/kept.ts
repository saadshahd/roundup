import { createSignal, type Signal } from "solid-js";

const keeper = <T extends string | boolean>(start: Exclude<T, Function>) => {
  const kept = new Map<string, Signal<T>>();

  return (key: string): Signal<T> => {
    const found = kept.get(key);

    if (found) return found;

    const [read, write] = createSignal<T>(start);
    const made: Signal<T> = [read, write];

    kept.set(key, made);

    return made;
  };
};

export const foldOpen = keeper<boolean>(false);

export const narrowShows = keeper<"list" | "detail">("list");
