import { plainFailure } from "../app/refusalCopy";
import { isDoor } from "./doorNode";
import { createEffect, createMemo, createSignal, onCleanup, untrack, type Accessor } from "solid-js";
import * as v from "valibot";
import type { AppSeam } from "../app/seam";
import type { Events } from "../app/events";
import type { Deliverable } from "@contracts/deliverable/Deliverable";
import type { Status } from "@contracts/Status";
import type { RailNode } from "@contracts/agent/RailNode";
import { descendantsOf, isWorkstream } from "./railTopology";
import { storageSchema, storedValue } from "./storage";

const acknowledgedSchema = storageSchema("roundup:unseen", v.record(v.string(), v.pipe(v.string(), v.regex(/^\d+$/))));

type Acknowledged = v.InferOutput<typeof acknowledgedSchema>;

export const unseenStorage = (path: string) => storedValue(`roundup:unseen:${path}`, acknowledgedSchema);

export type UnseenStorage = ReturnType<typeof unseenStorage>;

const finishTimesSchema = storageSchema("roundup:finish-times", v.record(v.string(), v.object({ count: v.string(), at: v.number() })));

const publicationsSchema = storageSchema("roundup:seen-publications", v.record(v.string(), v.boolean()));

export type UnseenState = {
  of(id: string): boolean;
  back(id: string): boolean;
  finishAt(id: string): number;
  publicationAt(id: string): number | null;
  publicationFailure(): string | null;
  publications: {
    records: Accessor<Deliverable[]>;
    failure: Accessor<string | null>;
    loading: Accessor<boolean>;
    reload: () => void;
  };
  below(id: string): boolean;
  any(): boolean;
};

const finishes = (node: RailNode): bigint => BigInt(isDoor(node) ? node.status?.finished ?? "0" : "0");

const backKey = (id: string) => `back:${id}`;

const returnedSince = (node: RailNode, seen: string | undefined): boolean => (node.returned_at ?? 0) > Number(seen ?? 0);

// What looking at a row marks as seen: its newest finish and its return from Later.
const viewedChanges = (node: RailNode, seen: Readonly<Record<string, string>>) => {
  const changes = {
    ...(BigInt(seen[node.id] ?? "0") < finishes(node) && { [node.id]: finishes(node).toString() }),
    ...(returnedSince(node, seen[backKey(node.id)]) && { [backKey(node.id)]: String(node.returned_at) }),
  };

  return Object.keys(changes).length > 0 ? changes : undefined;
};

export const createUnseen = (
  nodes: () => readonly RailNode[],
  selected: Accessor<string | null>,
  viewing: Accessor<boolean>,
  storage: Pick<UnseenStorage, "read" | "write"> = unseenStorage(""),
  publications?: { app: AppSeam; events: Events; path: string; observedAt: number },
): UnseenState => {
  const byId = createMemo(() => new Map(nodes().map(node => [node.id, node])));

  const workstreamChild = (node: RailNode): boolean => {
    const parent = node.kind === "agent" && node.parent !== null ? byId().get(node.parent) : undefined;

    return parent !== undefined && isWorkstream(parent);
  };

  const finishStorage = storedValue(`roundup:finish-times:${publications?.path ?? ""}`, finishTimesSchema);
  const [finishTimes, setFinishTimes] = createSignal(finishStorage.read() ?? {}, { ownedWrite: true });

  const retainFinish = (id: string, status: Pick<Status, "kind" | "finished" | "since">) => {
    if (status.kind !== "idle" && status.kind !== "done" && status.kind !== "blocked") return;
    // SAFETY: the updater below assigns it; flow analysis does not follow an assignment made inside a callback.
    let next = undefined as ReturnType<typeof finishTimes> | undefined;

    setFinishTimes(all => BigInt(status.finished) <= BigInt(all[id]?.count ?? "0") ? all : next = { ...all, [id]: { count: status.finished, at: status.since } });

    if (next) finishStorage.write(next);
  };

  if (publications) {
    const stop = publications.events.subscribe(event => {
      if (event.name !== "agent.status") return;
      const node = byId().get(event.data.id);

      if (node && BigInt(event.data.status.finished) <= finishes(node)) retainFinish(node.id, event.data.status);
    }, { replay: ["agent.status"] });

    onCleanup(stop);
  }

  createEffect(() => nodes().flatMap(node => isDoor(node) && node.status ? [{ id: node.id, kind: node.status.kind, finished: node.status.finished, since: node.status.since }] : []), retained => {
    for (const { id, ...status } of retained) retainFinish(id, status);
  });

  const saved = storage.read();
  const [read, setRead] = createSignal<Acknowledged>(saved ?? {});
  const [baselined, setBaselined] = createSignal(saved !== null);

  const acknowledge = (changes: Acknowledged) => {
    let next!: Acknowledged;

    setRead(all => next = { ...all, ...changes });
    storage.write(next);
  };

  createEffect(() => {
    const tree = nodes();

    if (baselined() || tree.length === 0) return undefined;

    return Object.fromEntries(tree.map((node) => [node.id, finishes(node).toString()]));
  }, counts => {
    if (!counts) return;

    setBaselined(true);
    acknowledge(counts);
  });

  const returned = (node: RailNode | undefined) => node !== undefined && returnedSince(node, read()[backKey(node.id)]);

  createEffect(() => {
    const node = viewing() ? byId().get(selected() ?? "") : undefined;

    if (!node || !baselined()) return undefined;

    return viewedChanges(node, read());
  }, changes => {
    if (changes) acknowledge(changes);
  });

  const publicationStorage = storedValue(`roundup:seen-publications:${publications?.path ?? ""}`, publicationsSchema);
  const retained = publicationStorage.read();
  const [seenPublications, setSeenPublications] = createSignal(retained);
  const [publicationFailure, setPublicationFailure] = createSignal<string | null>(null);

  const [catalogue, setCatalogue] = createSignal<Deliverable[]>();
  const [loading, setLoading] = createSignal(true);
  let requested = 0;

  const list = async (): Promise<Deliverable[] | null> => {
    if (!publications) return [];

    try {
      const records = await publications.app.rpc("deliverable.list", { home: null, maker: null });
      const previous = seenPublications();
      const next = { ...previous };

      for (const record of records) {
        if (!(record.id in next)) next[record.id] = previous === null && (publicationFailure() === null || record.published_at < publications.observedAt);
      }

      setSeenPublications(next);
      publicationStorage.write(next);
      setPublicationFailure(null);

      return records;
    } catch (error) {
      if (!(error instanceof Error)) throw error;
      setPublicationFailure(plainFailure(error));

      return null;
    }
  };

  const load = async () => {
    const mine = ++requested;
    const records = await list();

    if (mine !== requested) return;

    setCatalogue(previous => records ?? previous ?? []);
    setLoading(false);
  };

  const reload = () => {
    setLoading(true);
    void load();
  };

  void untrack(load);

  if (publications) {
    const stop = publications.events.subscribe(event => {
      if (event.name === "deliverable.changed") reload();
    });

    onCleanup(stop);
  }

  createEffect(() => {
    if (!viewing() || selected() === null) return undefined;

    const next = { ...seenPublications() };
    let changed = false;

    for (const record of catalogue() ?? []) {
      if (record.maker.kind === "agent" && record.maker.id === selected() && next[record.id] === false) {
        next[record.id] = true;
        changed = true;
      }
    }

    return changed ? next : undefined;
  }, next => {
    if (!next) return;

    setSeenPublications(next);
    publicationStorage.write(next);
  });

  const unseenPublications = createMemo(() => {
    const seen = seenPublications();
    const latest = new Map<string, number>();

    for (const record of catalogue() ?? []) {
      if (record.maker.kind === "agent" && seen?.[record.id] === false) latest.set(record.maker.id, Math.max(record.published_at, latest.get(record.maker.id) ?? record.published_at));
    }

    return latest;
  });

  const of = (id: string): boolean => {
    const node = byId().get(id);

    return baselined() && node !== undefined && (returned(node) || !workstreamChild(node) && finishes(node) > BigInt(read()[id] ?? "0"));
  };

  const back = (id: string): boolean => returned(byId().get(id));

  return {
    of, back,
    finishAt: id => finishTimes()[id]?.at ?? 0,
    publicationAt: id => {
      const node = byId().get(id);

      if (node && workstreamChild(node)) return null;

      return unseenPublications().get(id) ?? null;
    },
    publicationFailure,
    publications: {
      records: () => catalogue() ?? [],
      failure: publicationFailure,
      loading,
      reload,
    },
    below: (id) => descendantsOf(nodes(), id).some((node) => of(node.id)),
    any: () => nodes().some((node) => of(node.id)),
  };
};
