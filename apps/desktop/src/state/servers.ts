import { createSignal, onCleanup } from "solid-js";
import type { Accessor, Setter } from "solid-js";
import type { Server } from "@contracts/servers/Server";
import type { AppSeam } from "../app/seam";
import type { Events } from "../app/events";
import { logFailure } from "../app/log";
import { copy } from "./copy";

export const createServers = (app: AppSeam, events: Events, daemonExit: Accessor<unknown>) => {
  type Cell = [Accessor<readonly Server[]>, Setter<readonly Server[]>];

  const cells = new Map<string, Cell>();
  const asked = new Set<string>();
  const heard = new Set<string>();

  const cell = (id: string): Cell => {
    const found = cells.get(id);

    if (found) return found;
    const [get, set] = createSignal<readonly Server[]>([]);
    const made: Cell = [get, set];

    cells.set(id, made);

    return made;
  };

  onCleanup(events.subscribe(event => {
    if (event.name !== "agent.servers") return;
    heard.add(event.data.id);
    cell(event.data.id)[1](event.data.list.servers);
  }));

  return {
    read: (id: string): readonly Server[] => {
      const [get] = cell(id);

      if (!asked.has(id) && !daemonExit()) {
        asked.add(id);

        void app.rpc("agent.servers", { id }).then(list => { if (!heard.has(id)) cell(id)[1](list.servers); }, error => logFailure(copy.agentServersLog, error));
      }

      return get();
    },
  };
};

export type Servers = ReturnType<typeof createServers>;
