import { createSignal, type Accessor } from "solid-js";
import { captureFocus } from "../keys/focus";

export type PadCentreOpen = {
  name: string;
  heading?: string | undefined;
  /** The Door of the Rail row selected when the Pad opened; `null` when none was. */
  door: string | null;
  onLateFailure?: ((message: string) => void) | undefined;
  onFailureCleared?: (() => void) | undefined;
};

export type PadCentreState = {
  /** PA8: the one Pad that fills the centre, or `null`. */
  current: Accessor<PadCentreOpen | null>;
  open(name: string, options?: { heading?: string | undefined; onLateFailure?: (message: string) => void; onFailureCleared?: () => void }): void;
  close(): void;
};

/** `door` names the Door of the selected Rail row when a Pad opens. */
export const createPadCentre = (door: () => string | null): PadCentreState => {
  const [current, setCurrent] = createSignal<PadCentreOpen | null>(null);

  return {
    current,
    open: (name, options = {}) => {
      captureFocus(true);
      // A Pad opened from a Pad (a rename, a link) keeps the Door the first one named.
      setCurrent(previous => ({ name, door: previous?.door ?? door(), ...options }));
    },
    close: () => { setCurrent(null); },
  };
};
