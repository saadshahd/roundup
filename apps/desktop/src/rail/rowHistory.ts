import { createSignal, onCleanup } from "solid-js";
import type { ConnectedProject } from "../state/connectedProject";

export type Lately = { at: string; ids: readonly string[] };

export type RowHistory = {
  record(name: string, back: () => Promise<boolean>, again: () => Promise<boolean>): void;
  lately(moved: Lately): void;
};

const UNDO_SHOWN_MS = 5000;

export const createRowHistory = (undo: Pick<ConnectedProject["drafts"]["undo"], "recordRow">) => {
  const [latest, setLatest] = createSignal<Lately | null>(null, { ownedWrite: true });
  let timer: ReturnType<typeof setTimeout> | undefined;
  const clear = () => { clearTimeout(timer); setLatest(null); };

  onCleanup(() => clearTimeout(timer));

  return {
    latest, clear,
    lately: (moved: Lately) => {
      clearTimeout(timer);
      setLatest(moved);
      timer = setTimeout(clear, UNDO_SHOWN_MS);
    },
    record: (name: string, back: () => Promise<boolean>, again: () => Promise<boolean>) => undo.recordRow({ name, back: () => {
      clear();

      return back();
    }, again }, "rail"),
  };
};
