import { createStore, onCleanup } from "solid-js";
import type { Events } from "../app/events";

export const createRemovalFailures = (events: Events) => {
  const [lines, setLines] = createStore<Record<string, string>>({});
  const [causes, setCauses] = createStore<Record<string, string>>({});

  onCleanup(events.subscribe(event => {
    if (event.name !== "rail.removalFailed") return;

    setLines(draft => { for (const id of event.data.ids) draft[id] = event.data.text; });
    setCauses(draft => {
      for (const id of event.data.ids) delete draft[id];

      for (const { id, step, message } of event.data.causes) draft[id] = `${step}: ${message}`;
    });
  }));

  return {
    of: (id: string): string | null => lines[id] ?? null,
    causeOf: (id: string): string | null => causes[id] ?? null,
    clear: (id: string): void => {
      setLines(draft => { delete draft[id]; });
      setCauses(draft => { delete draft[id]; });
    },
  };
};
