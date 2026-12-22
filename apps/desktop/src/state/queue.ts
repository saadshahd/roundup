import { createEffect, createMemo, createSignal, onCleanup } from "solid-js";
import type { QueueEntry } from "@contracts/workstream/QueueEntry";
import type { Events } from "../app/events";
import type { AppSeam } from "../app/seam";
import { isProvisional, type RailState } from "./rail";

export type QueueView = {
  entryOf(workstream: string): QueueEntry | null;
  refresh(): Promise<void>;
};

export const createQueue = (app: AppSeam, events: Events, rail: RailState): QueueView => {
  const [entries, setEntries] = createSignal<readonly QueueEntry[]>([]);

  const refresh = async () => {
    try {
      setEntries((await app.rpc("workstream.queue", null)).entries);
    } catch {
    }
  };

  onCleanup(events.subscribe(event => { if (event.name === "workstream.queueChanged") void refresh(); }));

  const waiting = createMemo(() => rail.nodes.filter(node => node.kind === "workstream" && node.attempt === null && !isProvisional(node)).map(node => node.id).join());

  createEffect(waiting, ids => { if (ids !== "") void refresh(); else setEntries([]); });

  return {
    entryOf: workstream => entries().find(entry => entry.workstream === workstream) ?? null,
    refresh,
  };
};
