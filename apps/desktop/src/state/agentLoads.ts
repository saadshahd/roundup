import { createStore, onCleanup } from "solid-js";
import type { AgentLoad } from "@contracts/project/AgentLoad";
import type { Events } from "../app/events";

/** RE10700: each Agent's Mac load as the Daemon last pushed it; an Agent with none is absent. */
export const createAgentLoads = (events: Events) => {
  const [loads, setLoads] = createStore<Record<string, AgentLoad>>({});

  onCleanup(events.subscribe(event => {
    if (event.name !== "agent.resourcesChanged") return;

    const { id, load } = event.data;

    setLoads(draft => { if (load === null) delete draft[id]; else draft[id] = load; });
  }));

  return { of: (id: string): AgentLoad | null => loads[id] ?? null };
};
