import { createMemo, createSignal, onCleanup, untrack } from "solid-js";
import { captureFocus } from "../keys/focus";
import { renumbered } from "../state/renumber";
import type { Renumbering } from "../state/renumber";
import type { placesStorage, Place, Rect } from "./places";

export type Arrival = { host: HTMLElement; settled: () => boolean };

type Opening =
  | { kind: "idle" }
  | { kind: "opening"; key: string; selection: string | null; controller: AbortController; arrive: (arrival: Arrival) => void };

const IDLE: Opening = { kind: "idle" };

const sameRect = (a: Rect | undefined, b: Rect | undefined): boolean =>
  a === b || (a !== undefined && b !== undefined && a.x === b.x && a.y === b.y && a.w === b.w && a.h === b.h);

const samePlace = (a: Place, b: Place): boolean =>
  a.x === b.x && a.y === b.y && a.w === b.w && a.h === b.h && a.min === b.min && a.name === b.name && sameRect(a.restore, b.restore);

export const samePlaces = (a: Record<string, Place>, b: Record<string, Place>): boolean => {
  const entries = Object.entries(a);

  return entries.length === Object.keys(b).length && entries.every(([id, place]) => {
    const other = b[id];

    return other !== undefined && samePlace(place, other);
  });
};

const placesAfter = (moves: Renumbering, places: Record<string, Place>): Record<string, Place> => Object.fromEntries(Object.entries(places).flatMap(([id, place]) => {
  const now = renumbered(moves, id);

  return now === null ? [] : [[now, place]];
}));

export const createBubblesModel = (store: ReturnType<typeof placesStorage>, writable: () => boolean, rail?: { revealTerminal?: ((id: string) => void) | undefined }, moves: Renumbering = new Map()) => {
  let latest = placesAfter(moves, store.read());

  if (moves.size > 0) store.write(latest);

  const [shownPlaces, showPlaces] = createSignal<Record<string, Place>>(latest, { ownedWrite: true });

  const places = (): Record<string, Place> => {
    shownPlaces();

    return latest;
  };

  const setPlaces = (next: Record<string, Place>): void => {
    latest = next;
    showPlaces(next);
  };

  const persist = (next: Record<string, Place>): string | null => untrack(writable) ? store.write(next) : null;

  const commitPlaces = (next: Record<string, Place>): void => {
    setPlaces(next);
    persist(next);
  };

  const commitRename = (next: Record<string, Place>): string | null => {
    const failure = store.write(next);

    if (failure === null) setPlaces(next);

    return failure;
  };

  const reload = (): void => {
    setPlaces(store.read());
  };

  let began: Opening = IDLE;
  let kept: Record<string, string | null> = {};
  const [opening, setOpening] = createSignal<Opening>(IDLE);
  const [reserved, setReserved] = createSignal<Record<string, string | null>>({});
  const [wanted, setWanted] = createSignal<{ id: string; focus: ReturnType<typeof captureFocus> } | null>(null);

  if (rail) {
    rail.revealTerminal = (id) => setWanted({ id, focus: captureFocus(true) });
    onCleanup(() => { rail.revealTerminal = undefined; });
  }

  const begin = (next: Opening): void => {
    began = next;
    setOpening(next);
  };

  const hold = (next: Record<string, string | null>): void => {
    kept = next;
    setReserved(next);
  };

  const open = (selection: string | null, arrive: (arrival: Arrival) => void): { key: string; controller: AbortController } | null => {
    if (began.kind === "opening") return null;

    const key = crypto.randomUUID();
    const controller = new AbortController();

    begin({ kind: "opening", key, selection, controller, arrive });
    hold({ ...kept, [key]: null });

    return { key, controller };
  };

  const finish = (key: string): void => {
    if (began.kind === "opening" && began.key === key) begin(IDLE);

    if (kept[key] === null) {
      const { [key]: _released, ...rest } = kept;

      hold(rest);
    }
  };

  const arrive = (key: string, arrival: Arrival): void => {
    if (began.kind === "opening" && began.key === key) began.arrive(arrival);
  };

  const reserve = (key: string, id: string): void => {
    hold({ ...kept, [key]: id });
  };

  const renumber = (moves: Renumbering): void => {
    commitPlaces(placesAfter(moves, latest));

    hold(Object.fromEntries(Object.entries(kept).filter(([, id]) => id === null || !moves.has(id))));
  };

  const reservations = createMemo(() => {
    const entries = Object.entries(reserved());
    const keyOf = new Map<string, string>();

    for (const [key, id] of entries) if (id !== null && !keyOf.has(id)) keyOf.set(id, key);

    return { preparing: entries.filter(([, id]) => id === null).map(([key]) => key), keyOf };
  });

  return { places, commitPlaces, commitRename, reload, renumber, opening, open, arrive, finish, reserved, reserve, wanted, setWanted, reservations };
};
