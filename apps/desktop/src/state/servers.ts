import { createSignal, onCleanup } from "solid-js";
import type { Accessor, Setter } from "solid-js";
import type { LiveServer } from "@contracts/links/LiveServer";
import type { AppSeam } from "../app/seam";
import type { Events } from "../app/events";
import { logFailure } from "../app/log";
import { copy } from "./copy";

export const createServers = (app: AppSeam, events: Events, daemonExit: Accessor<unknown>) => {
  type Cell = [Accessor<LiveServer[]>, Setter<LiveServer[]>];

  const cells = new Map<string, Cell>();
  const asked = new Set<string>();
  const heard = new Set<string>();

  const cell = (id: string): Cell => {
    const found = cells.get(id);

    if (found) return found;
    const [get, set] = createSignal<LiveServer[]>([]);
    const made: Cell = [get, set];

    cells.set(id, made);

    return made;
  };

  onCleanup(events.subscribe(event => {
    if (event.name !== "agent.servers") return;
    heard.add(event.data.id);
    cell(event.data.id)[1](event.data.servers);
  }));

  return {
    read: (id: string): LiveServer[] => {
      const [get] = cell(id);

      if (!asked.has(id) && !daemonExit()) {
        asked.add(id);

        void app.rpc("agent.servers", { id }).then(servers => { if (!heard.has(id)) cell(id)[1](servers); }, error => logFailure(copy.agentServersLog, error));
      }

      return get();
    },
  };
};

export type Servers = ReturnType<typeof createServers>;
