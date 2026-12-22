import { createSignal, refresh } from "solid-js";
import { plainFailure } from "../app/refusalCopy";
import { createMessageToast } from "../ink/messageToast";
import { copy } from "./copy";

export const createSavedSetting = <T extends NonNullable<unknown>>(read: () => Promise<T>, { retry }: { retry: boolean }) => {
  const [failure, setFailure] = createSignal<string | null>(null);
  const [saving, setSaving] = createSignal(false);

  const [value, setValue] = createSignal<T | null>(async () => {
    try { return await read(); }
    catch (error) { if (!(error instanceof Error)) throw error; setFailure(plainFailure(error));

      return null; }
  }, { loadingValue: null });

  createMessageToast({
    started: true,
    get message() { return failure(); },
    dismiss: () => setFailure(null),
    get recover() { return retry && value() === null ? { run: () => refresh(value), label: copy.storageRetry } : undefined; },
  });

  const save = async (next: T, write: () => Promise<void>, done?: () => void) => {
    if (saving()) return;

    setSaving(true);

    try {
      await write();
      setValue(() => next);
      done?.();
      setFailure(null);
    } catch (error) {
      if (!(error instanceof Error)) throw error;

      setFailure(plainFailure(error));
    } finally { setSaving(false); }
  };

  return { value, saving, save, refuse: setFailure };
};
