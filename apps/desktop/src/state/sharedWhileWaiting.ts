import type PQueue from "p-queue";

export const sharedWhileWaiting = <Key>(queue: PQueue, run: (key: Key) => Promise<void>) => {
  const waiting = new Map<Key, Promise<void>>();

  return (key: Key): Promise<void> => {
    const shared = waiting.get(key);

    if (shared) return shared;

    let started = false;

    const job = queue.add(async () => {
      started = true;
      waiting.delete(key);
      await run(key);
    });

    if (!started) waiting.set(key, job);

    return job;
  };
};
