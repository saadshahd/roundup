import { createSignal } from "solid-js";

export const createReadYourWrites = <K, V>(initial: ReadonlyMap<K, V>) => {
  let kept = initial;
  const [signal, setSignal] = createSignal(initial);

  const read = () => {
    signal();

    return kept;
  };

  const write = (next: ReadonlyMap<K, V>) => {
    kept = next;
    setSignal(next);
  };

  return [read, write] as const;
};

