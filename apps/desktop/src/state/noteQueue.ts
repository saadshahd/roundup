import { plainFailure } from "../app/refusalCopy";
import { createSignal, type Accessor } from "solid-js";
import { createTriggerCache } from "@solid-primitives/trigger";
import type { Message } from "@contracts/message/Message";
import { handleEvent, type EventHandlers, type Events } from "../app/events";
import type { AppSeam, DaemonExit } from "../app/seam";

export type NoteFailure = { key: number; agent: string; message: number | null; cause: string };

export type NoteQueue = {
  rows(agent: string): readonly Message[];
  load(agent: string): void;
  full(agent: string): boolean;
  failure(agent: string): string | null;
  selected(agent: string): NoteFailure | null;
  dismiss(key: number): void;
  remove(message: Message): Promise<void>;
};

const waiting = (message: Message): boolean => message.status === "pending";

const INBOX_BOUND = 32;

const outsideBound = (message: Message): boolean => message.from.kind === "ext" && (message.body.startsWith("[digest]") || message.body.startsWith("[wake]"));

export const createNoteQueue = (app: AppSeam, events: Events, daemonExit: Accessor<DaemonExit | null>): NoteQueue => {
  const pending = new Map<string, Message[]>();
  const recipients = new Map<number, string>();
  const observed = new Set<number>();
  const [track, dirty] = createTriggerCache<string>();
  const [failures, setFailures] = createSignal<readonly NoteFailure[]>([]);
  const loaded = new Set<string>();

  const upsert = (message: Message): void => {
    observed.add(message.id);
    const previous = recipients.get(message.id);

    if (previous !== undefined) {
      const rows = pending.get(previous)!.filter(row => row.id !== message.id);

      if (rows.length === 0) pending.delete(previous);
      else pending.set(previous, rows);
      recipients.delete(message.id);
      dirty(previous);
    }

    if (waiting(message)) {
      const rows = [...pending.get(message.to) ?? []];
      const position = rows.findIndex(row => row.id > message.id);
      rows.splice(position === -1 ? rows.length : position, 0, message);
      pending.set(message.to, rows);
      recipients.set(message.id, message.to);
      dirty(message.to);
    }
  };

  let counter = 0;

  const fail = (agent: string, message: number | null, cause: string | null): void => void setFailures((all) => {
    const next = all.filter((failure) => failure.agent !== agent || failure.message !== message);

    return cause === null ? next : [...next, { key: ++counter, agent, message, cause }];
  });

  const clearMessage = (id: number): void => void setFailures((all) => all.filter((failure) => failure.message !== id));

  const settle = ({ data }: { data: Message }): void => {
    clearMessage(data.id);
    upsert(data);
  };

  const handlers: EventHandlers = {
    "message.sent": ({ data }) => upsert(data),
    "message.dropped": settle,
    "message.delivered": settle,
  };

  events.subscribe(event => handleEvent(handlers, event));

  const call = async (message: Message, run: () => Promise<Message>): Promise<void> => {
    if (daemonExit() !== null) return;

    try {
      await run();
      fail(message.to, message.id, null);
    } catch (error) {
      if (!(error instanceof Error)) throw error;

      fail(message.to, message.id, plainFailure(error));
    }
  };

  const selected = (agent: string): NoteFailure | null => failures().findLast((failure) => failure.agent === agent) ?? null;

  return {
    rows: (agent) => {
      track(agent);

      return [...pending.get(agent) ?? []];
    },
    full: (agent) => {
      track(agent);

      return (pending.get(agent) ?? []).filter(message => !outsideBound(message)).length >= INBOX_BOUND;
    },
    load: (agent) => {
      if (loaded.has(agent) || daemonExit() !== null) return;

      loaded.add(agent);
      void app.rpc("message.list", { to: agent, status: null }).then((all) => {
        fail(agent, null, null);

        for (const message of all) if (!observed.has(message.id)) upsert(message);
      }).catch((error) => {
        loaded.delete(agent);

        if (!(error instanceof Error)) throw error;

        fail(agent, null, plainFailure(error));
      });
    },
    failure: (agent) => selected(agent)?.cause ?? null,
    selected,
    dismiss: (key) => void setFailures((all) => all.filter((failure) => failure.key !== key)),
    remove: async (message) => {
      await call(message, () => app.rpc("message.drop", { id: message.id }));
    },
  };
};
