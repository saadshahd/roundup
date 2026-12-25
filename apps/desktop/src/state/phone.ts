import { createSignal, onCleanup } from "solid-js";
import type { Accessor } from "solid-js";
import type { PhoneLook } from "@contracts/phone/PhoneLook";
import type { AppSeam } from "../app/seam";
import type { Events } from "../app/events";

export const createPhoneView = (app: AppSeam, events: Events, daemonExit: Accessor<unknown>) => {
  const [looking, setLooking] = createSignal<PhoneLook[]>([]);
  const [hidden, setHidden] = createSignal<ReadonlySet<string> | undefined>(undefined);
  let asked = false;

  const load = () => {
    void app.rpc("phone.looking", null).then(setLooking, () => {});
    void app.rpc("phone.hidden", null).then(list => setHidden(new Set(list)), () => {});
  };

  onCleanup(events.subscribe(event => { if (event.name === "phone.changed") load(); }));

  const read = () => {
    if (!asked && !daemonExit()) {
      asked = true;
      load();
    }
  };

  return {
    lookOf: (agent: string): PhoneLook | undefined => {
      read();

      return looking().find(look => look.agent === agent);
    },
    hidden: (node: string): boolean => {
      read();

      return hidden()?.has(node) ?? false;
    },
    hiddenKnown: (): boolean => {
      read();

      return hidden() !== undefined;
    },
    disconnect: (phone: number) => app.rpc("phone.disconnect", { id: phone }),
    setHidden: (node: string, on: boolean) => app.rpc("phone.setHidden", { node, on }),
  };
};
