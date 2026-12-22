import { createMemo, type Accessor, createStore } from "solid-js";

type Entry<Cause> = { cause: Cause; stint: number | undefined };

type Stints<K> = { stints: ReadonlyMap<K, number>; next: number };

export const createItemFailures = <K, Cause = string>(present: Accessor<readonly K[] | "unknown">) => {
  const [record, setRecord] = createStore<Record<string, Entry<Cause> | undefined>>({});

  const stretches = createMemo<Stints<K>>((previous = { stints: new Map(), next: 0 }) => {
    const keys = present();

    if (keys === "unknown") return previous;
    let next = previous.next;
    const stints = new Map<K, number>();

    for (const key of keys) stints.set(key, previous.stints.get(key) ?? next++);

    return { stints, next };
  });

  const failure = (key: K): Cause | undefined => {
    const entry = record[String(key)];

    if (entry === undefined) return undefined;
    const keys = present();
    const stint = stretches().stints.get(key);

    if (keys === "unknown") return stint === entry.stint || entry.stint === undefined ? entry.cause : undefined;

    return stint !== undefined && (entry.stint === undefined || entry.stint === stint) ? entry.cause : undefined;
  };

  const fail = (key: K, cause: Cause): void => {
    const stint = stretches().stints.get(key);

    setRecord(draft => { draft[String(key)] = { cause, stint }; });
  };

  const clear = (key: K): void => {
    setRecord(draft => { delete draft[String(key)]; });
  };

  return { failure, fail, clear };
};
