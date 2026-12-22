import { createSignal } from "solid-js";
import type { Actor } from "@contracts/Actor";

export type Save =
  | { kind: "clean" }
  | { kind: "dirty"; due: "autosave" | "keep-mine" | null }
  | { kind: "sending"; text: string; version: number; over?: Actor | "unknown"; due?: "autosave" | "keep-mine" }
  | { kind: "conflict"; actor: Actor | "unknown"; version: number }
  | { kind: "paused" }
  | { kind: "deleted"; byMe: boolean };

export type SaveEvent =
  | { kind: "edited" }
  | { kind: "due"; due: "autosave" | "keep-mine" }
  | { kind: "send"; text: string; version: number; mine: boolean }
  | { kind: "applied"; version: number; current: boolean }
  | { kind: "refused" }
  | { kind: "skipped" }
  | { kind: "unknown" }
  | { kind: "external"; actor: Actor | "unknown"; version: number }
  | { kind: "resume" }
  | { kind: "settled" }
  | { kind: "gone"; byMe: boolean }
  | { kind: "back"; unseen?: { actor: Actor | "unknown"; version: number } };

type Handlers = { [K in SaveEvent["kind"]]: (save: Save, event: Extract<SaveEvent, { kind: K }>) => Save };

const dirty = (due: "autosave" | "keep-mine" | null): Save => ({ kind: "dirty", due });

const handlers: Handlers = {
  gone: (_, event) => ({ kind: "deleted", byMe: event.byMe }),
  settled: () => ({ kind: "clean" }),
  back: save => save,
  external: (save, event) => save.kind === "sending"
    ? { ...save, over: event.actor, version: event.version }
    : { kind: "conflict", actor: event.actor, version: event.version },
  skipped: save => save.kind === "dirty" ? dirty(null) : save,
  edited: save => save.kind === "clean" || save.kind === "dirty" && save.due !== "keep-mine" ? dirty(null) : save,
  due: (save, event) => {
    if (event.due === "keep-mine") {
      if (save.kind === "sending") return save.over === undefined ? save : { ...save, due: "keep-mine" };

      return save.kind === "conflict" ? save : dirty("keep-mine");
    }

    if (save.kind === "sending") return { ...save, due: save.due ?? "autosave" };

    return save.kind === "dirty" ? dirty(save.due ?? "autosave") : save;
  },
  send: (save, event) => {
    if (!(save.kind === "dirty" && save.due !== null || save.kind === "conflict" && event.mine)) return save;

    return { kind: "sending", text: event.text, version: event.version, ...save.kind === "conflict" && { over: save.actor } };
  },
  applied: (save, event) => {
    if (save.kind !== "sending") return save;

    if (save.version === event.version) return event.current ? { kind: "clean" } : dirty(save.due ?? null);

    return save.due === "keep-mine" ? dirty("keep-mine") : { kind: "conflict", actor: save.over ?? "unknown", version: save.version };
  },
  refused: save => {
    if (save.kind !== "sending") return save;

    return save.over === undefined ? dirty(null) : { kind: "conflict", actor: save.over, version: save.version };
  },
  unknown: save => save.kind === "sending" ? { kind: "paused" } : save,
  resume: save => save.kind === "paused" ? dirty("autosave") : save,
};

export const step = (save: Save, event: SaveEvent): Save => {
  if (save.kind !== "deleted") {
    // SAFETY: `handlers` is keyed by event kind, so the entry for `event.kind` takes exactly that event.
    return (handlers[event.kind] as (save: Save, event: SaveEvent) => Save)(save, event);
  }


  if (event.kind === "back") return event.unseen ? { kind: "conflict", ...event.unseen } : { kind: "clean" };

  return event.kind === "gone" ? { kind: "deleted", byMe: save.byMe || event.byMe } : save;
};

export const createSave = (initial: Save) => {
  const [save, set] = createSignal(initial, { ownedWrite: true });
  let version = 0;

  return {
    save,
    version: () => version,
    next: () => ++version,
    send: (event: SaveEvent) => set(previous => step(previous, event)),
  };
};
