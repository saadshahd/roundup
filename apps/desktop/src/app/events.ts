import type { Event as DaemonEvent } from "@contracts/Event";
import type { AppSeam, Unsubscribe } from "./seam";

export const REPLAYED_EVENTS = ["agent.status", "message.delivered", "message.dropped"] as const;

export type ReplayedName = (typeof REPLAYED_EVENTS)[number];

const isReplayed = (name: string): name is ReplayedName => REPLAYED_EVENTS.some(replayed => replayed === name);

export type Events = {
  subscribe(listener: (event: DaemonEvent) => void, options?: { replay?: readonly ReplayedName[] }): Unsubscribe;
};

export type EventHandlers = { [Name in DaemonEvent["name"]]?: (event: Extract<DaemonEvent, { name: Name }>) => void };

export const handleEvent = (handlers: EventHandlers, event: DaemonEvent): void => {
  // SAFETY: `handlers` is keyed by Event name, so the row under `event.name` takes this Event.
  (handlers[event.name] as ((event: DaemonEvent) => void) | undefined)?.(event);
};

export const connectEvents = async (app: AppSeam): Promise<Events> => {
  const listeners = new Map<(event: DaemonEvent) => void, readonly string[] | undefined>();
  let head: number | null = null;
  const kept: DaemonEvent[] = [];
  let pending = true;

  const keep = (event: DaemonEvent) => {
    if (isReplayed(event.name)) kept.push(event);
  };

  const isReplay = (event: DaemonEvent) => head !== null && event.seq !== undefined && event.seq <= head;

  const deliver = (event: DaemonEvent) => {
    const replayed = isReplay(event);

    for (const [listener, replay] of listeners) if (!replayed || replay?.includes(event.name)) listener(event);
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

  head = await app.subscribe(onEvent, { kept: true, names: [...REPLAYED_EVENTS] });

  return {
    subscribe: (listener, options) => {
      listeners.set(listener, options?.replay);

      if (options?.replay) {
        pending = false;

        for (const event of kept) if (isReplayed(event.name) && options.replay.includes(event.name)) listener(event);
      }

      return () => listeners.delete(listener);
    },
  };
};
