import { createEffect, createMemo, createSignal, onCleanup } from "solid-js";
import type { QueueEntry } from "@contracts/workstream/QueueEntry";
import type { Events } from "../app/events";
import type { AppSeam } from "../app/seam";
import { isProvisional, type RailState } from "./rail";

/** U3744: the Workstreams waiting to start, in the Daemon's order. */
export type QueueView = {
  /** The entry of a Workstream, or `null` once its Door started or it left the Queue. */
  entryOf(workstream: string): QueueEntry | null;
  refresh(): Promise<void>;
};

export const createQueue = (app: AppSeam, events: Events, rail: RailState): QueueView => {
  const [entries, setEntries] = createSignal<readonly QueueEntry[]>([]);

  const refresh = async () => {
    try {
      setEntries((await app.rpc("workstream.queue", null)).entries);
    } catch {
      // A Daemon without a Queue has none to show; the next Event asks again.
    }
  };

  onCleanup(events.subscribe(event => { if (event.name === "workstream.queueChanged") void refresh(); }));

  // Only a Workstream whose Door never started can be queued, so none waiting means nothing to ask.
  // A Row drawn before the Daemon holds it (U5991a) is not one, and a drawing alone asks nothing.
  const waiting = createMemo(() => rail.nodes.filter(node => node.kind === "workstream" && node.attempt === null && !isProvisional(node)).map(node => node.id).join());

  createEffect(waiting, ids => { if (ids !== "") void refresh(); else setEntries([]); });

  return {
    entryOf: workstream => entries().find(entry => entry.workstream === workstream) ?? null,
    refresh,
  };
};
