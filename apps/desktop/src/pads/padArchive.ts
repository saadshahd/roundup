import { createMemo, createSignal, onCleanup, untrack } from "solid-js";
import type { ArchivedPad } from "@contracts/pad/ArchivedPad";
import { applying } from "../app/pending";
import { RpcError } from "../app/seam";
import type { ConnectedProject } from "../state/connectedProject";
import type { PadList } from "./padList";

export type Fate =
  | { kind: "restoring" }
  | { kind: "restored"; home: string | null }
  | { kind: "putting-back" }
  | { kind: "refused"; why: "name-taken" | "not-restored" };

type Kept = { entry: ArchivedPad; fate: Fate };

const refusalOf = (error: Error): Fate => ({ kind: "refused", why: error instanceof RpcError && error.data?.kind === "undo-pad-name" ? "name-taken" : "not-restored" });

const isLive = (fate: Fate | undefined) => fate?.kind === "restored" || fate?.kind === "putting-back";

export const createPadArchive = (connected: ConnectedProject, list: PadList) => {
  const [read, setRead] = createSignal<readonly ArchivedPad[] | null>(null);
  const [failed, setFailed] = createSignal(false);
  const [kept, setKept] = createSignal<Readonly<Record<string, Kept>>>({});

  const reload = async () => {
    try {
      setRead(await connected.app.rpc("pad.archived", null));
      setFailed(false);
    } catch {
      setFailed(true);
    }
  };

  void reload();
  onCleanup(connected.events.subscribe(event => { if (event.name === "pad.deleted") void reload(); }));

  const entries = createMemo(() => {
    const archived = read() ?? [];
    const known = new Set(archived.map(entry => entry.incarnation));

    return [...archived, ...Object.values(kept()).map(one => one.entry).filter(entry => !known.has(entry.incarnation))].toSorted((a, b) => b.updated_at - a.updated_at);
  });

  const fate = (entry: ArchivedPad) => kept()[entry.incarnation]?.fate;
  const mark = (entry: ArchivedPad, next: Fate) => { setKept(all => ({ ...all, [entry.incarnation]: { entry, fate: next } })); };

  const drop = (entry: ArchivedPad) => { setKept(all => Object.fromEntries(Object.entries(all).filter(([incarnation]) => incarnation !== entry.incarnation))); };

  const restore = async (entry: ArchivedPad): Promise<boolean> => {
    mark(entry, { kind: "restoring" });
    const sent = await applying(() => connected.app.rpc("pad.restore", { project: entry.project, operation: entry.operation }));

    if (sent.kind !== "applied") {
      mark(entry, refusalOf(sent.error));

      return false;
    }

    mark(entry, { kind: "restored", home: sent.value.pad.home });
    await Promise.all([reload(), untrack(list.reload)]);

    return true;
  };

  const putBack = async (entry: ArchivedPad) => {
    const before = untrack(() => fate(entry));
    mark(entry, { kind: "putting-back" });
    const sent = await applying(() => connected.app.rpc("pad.delete", { name: entry.name, operation: crypto.randomUUID(), expectedIncarnation: entry.incarnation }));

    if (sent.kind === "applied") {
      await reload();
      drop(entry);
    } else if (before) mark(entry, before);

    return sent.kind === "applied";
  };

  return {
    entries,
    count: () => entries().filter(entry => !isLive(fate(entry))).length,
    failed: () => failed() && read() === null,
    fate,
    holds: (incarnation: string) => isLive(kept()[incarnation]?.fate),
    release: () => { setKept(all => Object.fromEntries(Object.entries(all).filter(([, one]) => one.fate.kind === "restoring" || one.fate.kind === "putting-back"))); },
    reload, restore, putBack,
  };
};

export type PadArchive = ReturnType<typeof createPadArchive>;
