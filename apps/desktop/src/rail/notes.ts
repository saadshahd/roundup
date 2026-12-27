import { createSignal, onCleanup } from "solid-js";
import { durationMs } from "../ui/reorderMotion";

export const createNotes = () => {
  const [notes, setNotes] = createSignal<ReadonlyMap<string, string>>(new Map(), { ownedWrite: true });
  const timers = new Map<string, ReturnType<typeof setTimeout>>();

  const tell = (id: string, words: string) => {
    clearTimeout(timers.get(id));
    setNotes(current => new Map(current).set(id, words));
    timers.set(id, setTimeout(() => {
      timers.delete(id);
      setNotes(current => new Map([...current].filter(([each]) => each !== id)));
    }, durationMs("--duration-copy")));
  };

  const hold = (id: string, words: string) => {
    clearTimeout(timers.get(id));
    timers.delete(id);
    setNotes(current => new Map(current).set(id, words));

    return () => { if (notes().get(id) === words) setNotes(current => new Map([...current].filter(([each]) => each !== id))); };
  };

  onCleanup(() => { timers.forEach(timer => clearTimeout(timer)); });

  return { notes, tell, hold };
};
