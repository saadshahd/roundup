import { createWritableMemo } from "@solid-primitives/memo";

export const createRestartable = <T, K = NonNullable<unknown> | null | undefined>(key: () => K, initial: T) => createWritableMemo<T>(() => {
  key();

  return initial;
});
