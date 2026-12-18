import { createSignal, onCleanup } from "solid-js";
import type { Accessor } from "solid-js";
import type { Program } from "@contracts/guard/Program";
import type { AppSeam } from "../app/seam";
import type { Events } from "../app/events";

export const createRefused = (app: AppSeam, events: Events, daemonExit: Accessor<unknown>) => {
  const [programs, setPrograms] = createSignal<Program[]>([]);
  let asked = false;

  const load = () => {
    void app.rpc("guard.refused", null).then(setPrograms, () => {});
  };

  onCleanup(events.subscribe(event => { if (event.name === "guard.refused") load(); }));

  return {
    programs: (): Program[] => {
      if (!asked && !daemonExit()) {
        asked = true;
        load();
      }

      return programs();
    },
  };
};
