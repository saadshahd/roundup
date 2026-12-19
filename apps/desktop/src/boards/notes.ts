import { createSignal } from "solid-js";
import * as v from "valibot";
import { copy } from "./copy";
import type { BoardElement } from "./excalidraw";

const REPLY_MS = 120_000;

export type Note = { id: string; ids: string[]; text: string; label: string };

type Draft = { noteId: string | null; ids: string[]; text: string };

type Outcome = { kind: "idle" | "sent" | "failed" | "unknown"; count: number };

type Live = ReadonlyMap<string, BoardElement>;

const extentSchema = v.object({
  width: v.optional(v.number(), 0),
  height: v.optional(v.number(), 0),
  points: v.optional(v.array(v.tuple([v.number(), v.number()]))),
});

const boundsOf = (element: BoardElement) => {
  const { width, height, points } = v.parse(extentSchema, element);

  if (points && points.length > 0) {
    const xs = points.map(point => element.x + point[0]);
    const ys = points.map(point => element.y + point[1]);

    return { left: Math.min(...xs), top: Math.min(...ys), right: Math.max(...xs), bottom: Math.max(...ys) };
  }

  return { left: element.x, top: element.y, right: element.x + width, bottom: element.y + height };
};

export const anchorOf = (ids: readonly string[], live: Live): { x: number; y: number } | null => {
  const found = ids.flatMap(id => {
    const element = live.get(id);

    return element ? [boundsOf(element)] : [];
  });

  if (found.length === 0) return null;

  return { x: Math.max(...found.map(box => box.right)), y: Math.min(...found.map(box => box.top)) };
};

export const labelOf = (ids: readonly string[], live: Live): string => {
  const elements = ids.flatMap(id => {
    const element = live.get(id);

    return element ? [element] : [];
  });

  if (elements.length === 1) {
    const only = elements[0];

    return only?.text ? copy.targetText(only.text) : (only?.type ?? copy.targetMany(0));
  }

  return copy.targetMany(elements.length);
};

export const createNotes = () => {
  const [notes, setNotes] = createSignal<readonly Note[]>([]);
  const [editor, setEditor] = createSignal<Draft | null>(null);
  const [flying, setFlying] = createSignal<ReadonlySet<string>>(new Set());
  const [outcome, setOutcome] = createSignal<Outcome>({ kind: "idle", count: 0 });
  const [live, setLiveMap] = createSignal<Live | null>(null);
  const [stillWaiting, setStillWaiting] = createSignal(false);
  const pending = new Set<string>();
  let serial = 0;

  const alive = (note: Note) => {
    const map = live();

    return map === null || note.ids.some(id => map.has(id));
  };

  const shown = () => notes().filter(note => flying().has(note.id) || alive(note));
  const waiting = () => shown().filter(note => !flying().has(note.id));

  const setLive = (map: Live | null) => {
    setLiveMap(map);

    const draft = editor();

    if (map !== null && draft !== null && !draft.ids.some(id => map.has(id))) setEditor(null);
  };

  const open = (ids: string[], note?: Note) =>
    setEditor(note ? { noteId: note.id, ids: note.ids, text: note.text } : { noteId: null, ids, text: "" });

  const close = () => setEditor(null);

  const save = (text: string) => {
    const draft = editor();
    const trimmed = text.trim();

    setEditor(null);

    if (draft === null || trimmed === "") return;

    const label = labelOf(draft.ids, live() ?? new Map());

    if (draft.noteId === null) {
      serial += 1;
      setNotes(all => [...all, { id: `note-${serial}`, ids: draft.ids, text: trimmed, label }]);
    } else {
      setNotes(all => all.map(note => (note.id === draft.noteId ? { ...note, text: trimmed } : note)));
    }
  };

  const remove = (id: string) => {
    setNotes(all => all.filter(note => note.id !== id));

    if (editor()?.noteId === id) setEditor(null);
  };

  const send = async (
    compose: (batch: readonly Note[], live: Live) => Promise<string>,
    deliver: (text: string) => Promise<boolean>,
  ) => {
    const batch = waiting().filter(note => !pending.has(note.id));

    if (batch.length === 0) {
      if (waiting().length > 0) setStillWaiting(true);

      return;
    }

    setStillWaiting(false);

    const taken = new Set(batch.map(note => note.id));

    taken.forEach(id => pending.add(id));
    const snapshot = live() ?? new Map();

    setFlying(all => new Set([...all, ...taken]));
    setOutcome({ kind: "idle", count: batch.length });

    const finish = (kind: "sent" | "failed" | "unknown") => {
      if (kind !== "unknown") {
        taken.forEach(id => pending.delete(id));
        setStillWaiting(false);
      }

      setFlying(all => new Set([...all].filter(id => !taken.has(id))));

      if (kind === "sent") setNotes(all => all.filter(note => !taken.has(note.id)));
      setOutcome({ kind, count: batch.length });
    };

    let settled = false;

    const timer = setTimeout(() => {
      if (!settled) finish("unknown");
    }, REPLY_MS);

    const sent = await compose(batch, snapshot).then(deliver, () => false);

    clearTimeout(timer);

    if (!settled) {
      settled = true;
      finish(sent ? "sent" : "failed");
    }
  };

  return { notes, shown, waiting, editor, flying, outcome, stillWaiting, setLive, open, close, save, remove, send, clearOutcome: () => setOutcome({ kind: "idle", count: 0 }) };
};

export type NoteStore = ReturnType<typeof createNotes>;
