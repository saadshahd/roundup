import { makeEventListener } from "@solid-primitives/event-listener";
import { createContext, createSignal, type Accessor } from "solid-js";

const ENTER = 13;

export type Writing = {
  active: Accessor<boolean>;
  typed(bytes: Uint8Array): void;
  switched(): void;
};

export const createWriting = (inFront: () => boolean): Writing => {
  const [active, setActive] = createSignal(false);
  const away = () => { if (!inFront()) setActive(false); };

  makeEventListener(window, "blur", away);
  makeEventListener(document, "visibilitychange", away);

  return {
    active,
    typed: bytes => {
      if (bytes.length > 0) setActive(!bytes.includes(ENTER));
    },
    switched: () => setActive(false),
  };
};

export const WritingContext = createContext<Writing | null>(null);
