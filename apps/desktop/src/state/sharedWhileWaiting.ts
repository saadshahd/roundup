import type PQueue from "p-queue";

export const sharedWhileWaiting = <Key, Result = void>(queue: PQueue, run: (key: Key) => Promise<Result>) => {
  const waiting = new Map<Key, Promise<Result>>();

  return (key: Key): Promise<Result> => {
    const shared = waiting.get(key);

    if (shared) return shared;

    let started = false;

    const job = queue.add(async () => {
      started = true;
      waiting.delete(key);

      return run(key);
    });

    if (!started) waiting.set(key, job);

    return job;
  };
};
