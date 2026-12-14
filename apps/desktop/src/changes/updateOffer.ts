import { createMemo, createSignal, onCleanup, untrack } from "solid-js";
import { createMessageToast } from "../ink/messageToast";
import { copy } from "./copy";

type Entry = { key: () => string; active: () => boolean; reload: () => void };

export type UpdateOffer = { add: (entry: Entry) => void };

export const createUpdateOffer = (name: () => string): UpdateOffer => {
  const [entries, setEntries] = createSignal<readonly Entry[]>([], { ownedWrite: true });
  const [dismissed, setDismissed] = createSignal<readonly string[]>([]);
  const pending = createMemo(() => entries().filter(entry => entry.active() && !dismissed().includes(entry.key())));

  createMessageToast({
    started: true,
    notice: true,
    get message() {
      const count = pending().length;

      return count === 0 ? null : count === 1 ? copy.updatedFile(name()) : copy.updatedFiles(name(), count);
    },
    dismiss: () => setDismissed(list => [...list, ...untrack(pending).map(entry => entry.key())]),
    recover: { run: () => untrack(pending).forEach(entry => entry.reload()), label: copy.reload },
  });

  return {
    add: entry => {
      setEntries(list => [...list, entry]);
      onCleanup(() => setEntries(list => list.filter(each => each !== entry)));
    },
  };
};
