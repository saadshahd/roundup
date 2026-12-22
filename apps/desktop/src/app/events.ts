import type { Event as DaemonEvent } from "@contracts/Event";
import type { AppSeam, Unsubscribe } from "./seam";

export type Events = {
  subscribe(listener: (event: DaemonEvent) => void, options?: { replay?: boolean }): Unsubscribe;
};

export type EventHandlers = { [Name in DaemonEvent["name"]]?: (event: Extract<DaemonEvent, { name: Name }>) => void };

export const handleEvent = (handlers: EventHandlers, event: DaemonEvent): void => {
  // SAFETY: `handlers` is keyed by Event name, so the row under `event.name` takes this Event.
  (handlers[event.name] as ((event: DaemonEvent) => void) | undefined)?.(event);
};

export const connectEvents = async (app: AppSeam): Promise<Events> => {
  const listeners = new Map<(event: DaemonEvent) => void, boolean>();
  let head: number | null = null;
  const kept = new Map<string, DaemonEvent>();
  let sequence = 0;
  let pending = true;

  const keep = (event: DaemonEvent) => {
    const key = event.name === "agent.resourcesChanged" ? `resources:${event.data.id}` : `event:${sequence++}`;

    kept.delete(key);
    kept.set(key, event);
  };

  const isReplay = (event: DaemonEvent) => head !== null && event.seq !== undefined && event.seq <= head;

  const deliver = (event: DaemonEvent) => {
    const replayed = isReplay(event);

    for (const [listener, replay] of listeners) if (replay || !replayed) listener(event);
  };

  const onEvent = (event: DaemonEvent) => {
    if (head === null) {
      keep(event);

      return;
    }

    if (isReplay(event)) keep(event);

    if (pending && isReplay(event)) return;

    deliver(event);
  };

  head = await app.subscribe(onEvent, { kept: true });

  return {
    subscribe: (listener, options) => {
      listeners.set(listener, options?.replay === true);

      if (options?.replay === true) {
        pending = false;

        for (const event of kept.values()) listener(event);
      }

      return () => listeners.delete(listener);
    },
  };
};
