import { createEffect, createSignal, type Accessor } from "solid-js";
import type { Machine } from "@contracts/machine/Machine";
import type { AppSeam, DaemonExit } from "../app/seam";

export const createMachines = (app: AppSeam, now: Accessor<number>, daemonExit: Accessor<DaemonExit | null>) => {
  const [list, setList] = createSignal<Machine[]>([]);
  const [loaded, setLoaded] = createSignal(false);
  const online = () => list().filter(machine => machine.reachable !== false);

  return {
    any: () => online().length > 0,
    names: () => online().map(machine => machine.name),
    offline: (name: string) => {
      const entry = list().find(machine => machine.name === name);

      return loaded() && (entry === undefined || entry.reachable === false);
    },
    away: (name: string) => list().find(machine => machine.name === name)?.away === true,
    watch: (visible: Accessor<boolean>) => {
      createEffect(() => {
        now();

        return visible() && !daemonExit();
      }, active => {
        if (!active) return;

        let stale = false;

        void app.rpc("machine.list", null).then(({ machines }) => {
          if (stale) return;

          setList(machines);
          setLoaded(true);
        }, () => {});

        return () => { stale = true; };
      });
    },
  };
};
