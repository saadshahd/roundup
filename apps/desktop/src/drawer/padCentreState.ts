import { createSignal, type Accessor } from "solid-js";
import type { Events } from "../app/events";
import { captureFocus } from "../keys/focus";

export type PadCentreOpen = {
  name: string;
  heading?: string | undefined;
  door: string | null;
  onLateFailure?: ((message: string) => void) | undefined;
  onFailureCleared?: (() => void) | undefined;
};

export type PadCentreState = {
  current: Accessor<PadCentreOpen | null>;
  open(name: string, options?: { heading?: string | undefined; onLateFailure?: (message: string) => void; onFailureCleared?: () => void }): void;
  close(): void;
  shut: Accessor<PadCentreOpen | null>;
  shutDown(): void;
};

export const createPadCentre = (door: () => string | null, events: Pick<Events, "subscribe">): PadCentreState => {
  const [current, setCurrent] = createSignal<PadCentreOpen | null>(null);
  const [shut, setShut] = createSignal<PadCentreOpen | null>(null);

  events.subscribe((event) => {
    if (event.name === "pad.renamed") setShut(previous => previous?.name === event.data.previous_name ? { ...previous, name: event.data.name } : previous);
    else if (event.name === "pad.deleted") setShut(previous => previous?.name === event.data.name ? null : previous);
  });

  return {
    current,
    open: (name, options = {}) => {
      captureFocus(true);
      setShut(null);
      setCurrent(previous => ({ name, door: previous?.door ?? door(), ...options }));
    },
    close: () => { setShut(null); setCurrent(null); },
    shut,
    shutDown: () => {
      const open = current();

      if (open === null) return;
      setShut(open);
      setCurrent(null);
    },
  };
};
