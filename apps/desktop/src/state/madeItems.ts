import { createSignal, onCleanup } from "solid-js";
import type { Accessor, Setter } from "solid-js";
import type { MadeItem } from "@contracts/links/MadeItem";
import type { AppSeam } from "../app/seam";
import type { Events } from "../app/events";
import { logFailure } from "../app/log";
import { copy } from "./copy";

export const createMadeItems = (app: AppSeam, events: Events, daemonExit: Accessor<unknown>) => {
  type Cell = [Accessor<MadeItem[]>, Setter<MadeItem[]>];

  const cells = new Map<string, Cell>();
  const asked = new Set<string>();

  const cell = (id: string): Cell => {
    const found = cells.get(id);

    if (found) return found;
    const [get, set] = createSignal<MadeItem[]>([]);
    const made: Cell = [get, set];

    cells.set(id, made);

    return made;
  };

  const load = (id: string) => void app.rpc("agent.made", { id }).then(list => cell(id)[1](list), error => logFailure(copy.agentMadeLog, error));

  onCleanup(events.subscribe(event => {
    if (event.name === "agent.made") load(event.data.id);
  }));

  return {
    read: (id: string): MadeItem[] => {
      const [get] = cell(id);

      if (!asked.has(id) && !daemonExit()) {
        asked.add(id);
        load(id);
      }

      return get();
    },
    refresh: load,
  };
};

export type MadeItems = ReturnType<typeof createMadeItems>;
