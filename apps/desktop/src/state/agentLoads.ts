import { createSignal, createStore, onCleanup } from "solid-js";
import type { AgentLoad } from "@contracts/project/AgentLoad";
import type { AppSeam } from "../app/seam";
import type { Events } from "../app/events";

export const createAgentLoads = (app: Pick<AppSeam, "rpc">, events: Events) => {
  const [loads, setLoads] = createStore<Record<string, AgentLoad>>({});

  const [answered, setAnswered] = createSignal(false);

  const pushed = new Set<string>();

  onCleanup(events.subscribe(event => {
    if (event.name !== "agent.resourcesChanged") return;

    const { id, load } = event.data;

    pushed.add(id);
    setLoads(draft => { if (load === null) delete draft[id]; else draft[id] = load; });
  }));

  let asked = false;

  const readOnce = () => {
    if (asked) return;

    asked = true;
    void app.rpc("agent.loads", null).then(first => setLoads(draft => { for (const { id, load } of first) if (load !== null && !pushed.has(id)) draft[id] = load; }), () => {}).then(() => setAnswered(true));
  };

  return { of: (id: string): AgentLoad | null => loads[id] ?? null, readOnce, answered };
};
