import { createWritableMemo } from "@solid-primitives/memo";

export const createRestartable = <T, K = NonNullable<unknown> | null | undefined>(key: () => K, initial: T, first = initial) => createWritableMemo<T>((prior?: T) => {
  key();

  return prior === undefined ? first : initial;
});
