import { storageCopy } from "./copy";
import { createSignal } from "solid-js";
import PQueue from "p-queue";
import { sharedWhileWaiting } from "./sharedWhileWaiting";
import pRetry from "p-retry";
import * as v from "valibot";
import { webviewDataPath } from "../app/tauri";
import { logFailure } from "../app/log";
import { load } from "@tauri-apps/plugin-store";

const schemas = new Map<string, v.GenericSchema>();

/** Register the existing family parser before App initialization validates native records. */
export const storageSchema = <T extends v.GenericSchema>(family: string, schema: T): T => {
  schemas.set(family, schema);

  return schema;
};

const familyOf = (key: string) => [...schemas.keys()].find(family => key === family || key.startsWith(`${family}:`));

const recordSchema = v.union([
  v.strictObject({ version: v.literal(1), value: v.unknown() }),
  v.strictObject({ version: v.literal(1), removed: v.literal(true) }),
]);

let restored = new Map<string, unknown>();

let plugin: Awaited<ReturnType<typeof load>> | undefined;

let browser: Storage | undefined;

let initialized = false;

let adapterRevision = 0;

const saveRetry = { retries: 3, minTimeout: 250, maxTimeout: 4000, factor: 2, randomize: true };

const queue = new PQueue({ concurrency: 1 });

const latest = new Map<string, Promise<string | null>>();

const inflight = new Set<Promise<unknown>>();

const tracked = <T,>(work: Promise<T>): Promise<T> => {
  inflight.add(work);
  void work.finally(() => inflight.delete(work));

  return work;
};

const unsettled = new Map<string, string[]>();

const [opened, setOpened] = createSignal<object>({});

export const storageOpened = opened;

const [failures, setFailures] = createSignal<{ key: string; cause: string; retry: () => Promise<string | null> }[]>([]);

export const storageProblems = failures;

const reopen = async () => {
  const previous = plugin;
  plugin = undefined;

  if (previous) await previous.close();
  const store = await load("work.json", { autoSave: false, defaults: {} });
  plugin = store;
  restored = new Map(await store.entries<unknown>());

  return store;
};

export const useBrowserStorage = (adapter: Storage) => {
  adapterRevision++;
  browser = adapter;
  initialized = true;
  setFailures([]);
  setOpened({});
};

export const storageIdle = async (): Promise<void> => {
  while (inflight.size > 0) await Promise.allSettled(inflight);
  await queue.onIdle();
};

export const deleteSavedWork = () => {
  for (const key of Object.keys(window.localStorage).filter(each => each.startsWith("roundup:"))) window.localStorage.removeItem(key);
};

export const initializeStorage = async (): Promise<null | { status: "incompatible"; folder: string; message: string } | { status: "failed"; message: string }> => {
  browser = undefined;
  initialized = false;

  try {
    for (let index = 0; index < window.localStorage.length; index++) {
      if (window.localStorage.key(index)?.startsWith("roundup:")) {
        const folder = await webviewDataPath();

        return { status: "incompatible", folder, message: storageCopy.incompatible(folder) };
      }
    }

    await reopen();

    for (const [key, raw] of restored) {
      const family = familyOf(key);

      if (family === undefined) continue;
      const record = v.parse(recordSchema, raw);

      if ("value" in record) v.parse(schemas.get(family)!, record.value);
    }

    initialized = true;
    setOpened({});

    return null;
  } catch (error) {
    return { status: "failed", message: storageCopy.restoreFailure(error instanceof Error ? error.message : String(error)) };
  }
};

export const removeStoredKeys = (prefix: string): Promise<string | null> => queue.add(async () => {
  try {
    if (browser) {
      const found = Array.from({ length: browser.length }, (_, index) => browser!.key(index)).filter((each): each is string => each?.startsWith(prefix) === true);

      for (const key of found) browser.removeItem(key);

      return null;
    }

    const keys = [...restored.keys()].filter(each => each.startsWith(prefix));

    if (!plugin || keys.length === 0) return null;

    for (const key of keys) await plugin.delete(key);
    await plugin.save();

    for (const key of keys) restored.delete(key);

    return null;
  } catch (error) { return error instanceof Error ? error.message : String(error); }
});

type SaveOutcome<T> = { failure: string | null; base: T | null };

type Restore<T> =
  | { status: "missing" }
  | { status: "restored"; value: T }
  | { status: "failed"; cause: "unreadable" | "invalid" };

const readStored = (key: string): Restore<unknown> => {
  if (browser) {
    let bytes: string | null;

    try { bytes = browser.getItem(key); } catch { bytes = browser.getItem(key); }

    if (bytes === null) return { status: "missing" };

    try { return { status: "restored", value: JSON.parse(bytes) }; } catch { return { status: "failed", cause: "invalid" }; }
  }

  if (!restored.has(key)) return { status: "missing" };
  const record = v.safeParse(recordSchema, restored.get(key));

  if (!record.success) return { status: "failed", cause: "invalid" };

  if ("removed" in record.output) return { status: "missing" };

  return { status: "restored", value: structuredClone(record.output.value) };
};

export const storedValue = <T>(key: string, schema: v.GenericSchema<unknown, T>, onRetained?: () => void) => {
  const restore = (): Restore<T> => {
    if (!initialized) return { status: "failed", cause: "unreadable" };

    try {
      const read = readStored(key);

      if (read.status !== "restored") return read;
      const parsed = v.safeParse(schema, read.value);

      return parsed.success ? { status: "restored", value: parsed.output } : { status: "failed", cause: "invalid" };
    } catch {
      return { status: "failed", cause: "unreadable" };
    }
  };

  const commit = (value: T | null, remove: boolean, expected?: T | null, reread = false): Promise<string | null> => {
    const revision = adapterRevision;

    let bytes: string;
    let record: string;
    let read: string;

    try {
      bytes = JSON.stringify(value);
      read = remove ? "null" : JSON.stringify(v.parse(schema, JSON.parse(bytes)));
      record = JSON.stringify(remove ? { version: 1, removed: true } : { version: 1, value: JSON.parse(bytes) });
    } catch (error) { return Promise.resolve((error instanceof Error ? error.message : String(error))); }

    const earlier = new Set(unsettled.get(key));
    unsettled.set(key, [...unsettled.get(key) ?? [], read]);

    const verify = async (): Promise<T | null> => {
      if (!initialized) throw new Error(storageCopy.notRestored);

      if (!browser && reread) await reopen();
      const current = restore();

      if (current.status === "failed" && (current.cause === "unreadable" || expected !== undefined)) throw new Error(storageCopy.readFailure(current.cause));
      const saved = current.status === "restored" ? current.value : null;

      if (expected !== undefined && JSON.stringify(saved) !== JSON.stringify(expected)
        && JSON.stringify(saved) !== read && !earlier.has(JSON.stringify(saved))) throw new Error(storageCopy.changed);

      return expected === undefined ? saved : expected;
    };

    const apply = async () => {
      if (!browser) {
        if (!plugin) throw new Error(storageCopy.notRestored);
        await plugin.set(key, JSON.parse(record));
        await plugin.save();
        restored.set(key, JSON.parse(record));

        return;
      }

      if (remove) browser.removeItem(key); else browser.setItem(key, bytes);
    };

    const attempt = () => queue.add(async (): Promise<SaveOutcome<T>> => {
      // PQueue starts an idle job synchronously; callers rely on the commit settling a tick later, as the promise chain did.
      await Promise.resolve();

      if (revision !== adapterRevision) return { failure: storageCopy.replaced, base: null };
      let base: T | null = expected ?? null;

      try {
        base = await verify();
        await apply();

        return { failure: null, base };
      } catch (error) { return { failure: error instanceof Error ? error.message : String(error), base }; }
    });

    const superseded = () => latest.get(key) !== pending;

    const settle = async (): Promise<string | null> => {
      let outcome: SaveOutcome<T> = { failure: storageCopy.replaced, base: null };
      const ended = () => revision !== adapterRevision || superseded();

      await pRetry(async attemptNumber => {
        if (attemptNumber > 1 && ended()) return;
        outcome = await attempt();

        if (outcome.failure !== null) throw new Error(outcome.failure);
      }, { ...saveRetry, shouldRetry: () => outcome.failure !== storageCopy.changed && !ended() }).catch(() => {
        if (!ended()) logFailure(key, outcome.failure);
      });

      const { failure, base } = outcome;

      if (revision !== adapterRevision) return failure;

      if (superseded()) return latest.get(key)!;

      if (failure === null) onRetained?.();
      setFailures(previous => [
        ...previous.filter(entry => entry.key !== key),
        ...(failure === null ? [] : [{ key, cause: failure, retry: () => commit(remove ? null : v.parse(schema, JSON.parse(bytes)), remove, base, true) }]),
      ]);

      return failure;
    };

    const pending: Promise<string | null> = settle();
    latest.set(key, pending);
    inflight.add(pending);
    void pending.finally(() => {
      inflight.delete(pending);
      const queued = unsettled.get(key) ?? [];
      queued.splice(queued.indexOf(read), 1);
    });

    return pending;
  };

  return {
    restore,
    clear: () => commit(null, true),
    read: (): T | null => {
      const result = restore();

      return result.status === "restored" ? result.value : null;
    },
    write: (value: T, expected?: T | null) => commit(value, false, expected),
    refresh: (): Promise<string | null> => {
      return queue.add(async () => {
        if (browser) return null;

        try {
          await reopen();

          return null;
        } catch (error) { return (error instanceof Error ? error.message : String(error)); }
      });
    },
  };
};

export const keptValue = <T extends object>(key: string, schema: v.GenericSchema<unknown, T>) => {
  const storage = storedValue(key, schema);

  const [written, setWritten] = createSignal<{ value: T } | null>(() => {
    storageOpened();

    return null;
  });

  let pending = 0;

  return {
    read: (): T | null => {
      storageOpened();

      return written()?.value ?? storage.read();
    },
    write: (value: T): void => {
      setWritten({ value });
      pending += 1;
      void storage.write(value).then(failure => {
        pending -= 1;

        if (pending === 0 && failure === null) setWritten(null);
      });
    },
  };
};

const draftValue = v.record(v.string(), v.union([
  v.string(), v.number(), v.boolean(), v.null(), v.array(v.string()),
]));

const destination = v.strictObject({ surface: v.string(), object: v.string(), recipient: v.nullable(v.string()) });

const selection = v.nullable(v.strictObject({
  start: v.pipe(v.number(), v.integer(), v.minValue(0)),
  end: v.pipe(v.number(), v.integer(), v.minValue(0)),
  direction: v.picklist(["forward", "backward", "none"]),
}));

const draftSchema = v.strictObject({
  revision: v.string(),
  destination,
  value: draftValue,
  selection,
  status: v.picklist(["draft", "pending", "unknown", "failed"]),
  policy: v.picklist(["ordinary", "credential"]),
});

const draftsSchema = storageSchema("roundup:drafts", v.pipe(
  v.strictObject({ version: v.literal(1), drafts: v.array(draftSchema) }),
  v.check(({ drafts }) => drafts.every((draft) => draft.policy === "ordinary")
    && new Set(drafts.map((draft) => draft.revision)).size === drafts.length),
));

type Draft = v.InferOutput<typeof draftSchema>;

type Destination = Draft["destination"];

type DraftRefusal =
  | { operation: "restore"; cause: "unreadable" | "invalid" }
  | { operation: "retain"; cause: "capacity" | "write" | "changed" };

type DraftProblem = {
  project: string;
  destination: Destination | null;
  revision: string | null;
} & DraftRefusal;

type RetainedDraft = { draft: Draft; retained: Promise<DraftProblem | null> };

const sameDestination = (a: Destination, b: Destination) =>
  a.surface === b.surface && a.object === b.object && a.recipient === b.recipient;

const unparsable = (drafts: readonly Draft[], parsers: ReadonlyMap<string, v.GenericSchema>) => drafts.find(draft => {
  const schema = parsers.get(draft.destination.surface);

  return schema !== undefined && !v.safeParse(schema, draft.value).success;
});

export const selectionOf = (field: HTMLInputElement | HTMLTextAreaElement) =>
  ({ start: field.selectionStart ?? 0, end: field.selectionEnd ?? 0, direction: field.selectionDirection ?? "none" });

const retiredSurfaces: ReadonlySet<string> = new Set(["rail-clear", "orders", "terminal_selection"]);

const unshown = (saved: readonly Draft[], project: string): Draft[] => saved.filter((draft, index) => retiredSurfaces.has(draft.destination.surface)
  || (draft.destination.surface === "header" && draft.destination.object !== project)
  || (draft.status === "failed" && saved.slice(index + 1).some(newer => sameDestination(newer.destination, draft.destination))));

const withRestored = (inMemory: readonly Draft[], saved: readonly Draft[], retired: ReadonlySet<string>): Draft[] => {
  const known = new Set(inMemory.map(draft => draft.revision));

  return [...saved.flatMap((draft): Draft[] => known.has(draft.revision) || retired.has(draft.revision) ? [] : [{
    ...draft, status: draft.status === "pending" ? "unknown" : draft.status,
  }]), ...inMemory];
};

const replacedBy = (target: Destination, revision?: string | null) => (previous: Draft) =>
  previous.status === "draft" && sameDestination(previous.destination, target) && (revision === undefined || previous.revision === revision);

/** One holder per open Project. Owners supply whole forms and original machine identities.
 * Reading/copying never submits, changes the current draft, or resumes autosave.
 * Credential drafts remain memory-only; vendor Terminal buffers must never enter this holder.
 * Values contain named scalar fields/string selections; editor documents remain exact source strings.
 * list()/problem() are reactive; list() returns copies, oldest first; the last draft for a destination is current.
 * submit() marks a snapshot before the owner sends; settle() requires that revision's actual outcome.
 * Unknown acceptance requires reconciliation by the owner, never another submit() here.
 * edit returns recoverable memory and a retained promise; submit awaits its retention result.
 * problem() reports retention and restore failures without claiming pending work durable.
 * retry() retries storage only. Owners render copy/retry/selected discard beside that problem.
 */
export const draftStorage = (project: string) => {
  const storage = storedValue(`roundup:drafts:${project}`, draftsSchema);
  let inMemory: Draft[] = [];
  let reported: DraftProblem | null = null;
  let publish = (): void => undefined;

  const current = (): Draft[] => inMemory;

  const hold = (next: Draft[]): void => {
    inMemory = next;
    publish();
  };

  const report = (next: DraftProblem | null): DraftProblem | null => {
    reported = next;
    publish();

    return next;
  };

  const [editors, setEditors] = createSignal<Destination[]>([], { ownedWrite: true });
  let accepted = new Set([""]);
  const schemas = new Map<string, v.GenericSchema>();
  let incompatible = false;
  const removed = new Set<string>();
  const retaining = new PQueue({ concurrency: 1 });
  let lastAffected: Draft | null = null;
  const saving = sharedWhileWaiting<null, DraftProblem | null>(retaining, async () => persist(lastAffected, current().filter(draft => draft.policy === "ordinary"), [...removed]));

  const validateSaved = (saved: Draft[]): boolean => {
    const invalid = unparsable(saved, schemas);

    if (!invalid) return true;

    incompatible = true;
    report({ project, destination: invalid.destination, revision: invalid.revision, operation: "restore", cause: "invalid" });

    return false;
  };

  const restore = () => {
    const result = storage.restore();

    if (result.status === "failed") {
      if (!incompatible) report({ project, destination: null, revision: null, operation: "restore", cause: result.cause });

      return false;
    }

    const saved = result.status === "restored" ? result.value.drafts : [];

    if (!validateSaved(saved)) return false;

    incompatible = false;
    accepted = new Set([JSON.stringify(saved)]);

    for (const draft of unshown(saved, project)) removed.add(draft.revision);

    hold(withRestored(current(), saved, removed));

    return true;
  };

  restore();

  const [kept, setKept] = createSignal(inMemory, { ownedWrite: true });
  const [flagged, setFlagged] = createSignal<DraftProblem | null>(reported, { ownedWrite: true });
  publish = () => {
    setKept(inMemory);
    setFlagged(reported);
  };

  const listed = (keep: (draft: Draft) => boolean = () => true): Draft[] => kept().filter(keep).map(draft => structuredClone(draft));

  const persist = async (affected: Draft | null, ordinary: Draft[], discarded: string[]): Promise<DraftProblem | null> => {
    if (incompatible) return reported;

    const refuse = (refusal: DraftRefusal) => report({ project, destination: affected?.destination ?? null, revision: affected?.revision ?? null, ...refusal });

    const result = storage.restore();

    if (result.status === "failed") return refuse({ operation: "restore", cause: result.cause });

    const saved = result.status === "restored" ? result.value.drafts : [];

    if (!validateSaved(saved)) return reported;

    if (!accepted.has(JSON.stringify(saved))) return refuse({ operation: "retain", cause: "changed" });

    if (!validateSaved(ordinary)) return reported;

    const value = { version: 1 as const, drafts: ordinary };

    if (new TextEncoder().encode(JSON.stringify(value)).byteLength > 10 * 1024 * 1024) return refuse({ operation: "retain", cause: "capacity" });

    const failure = await storage.write(value, result.status === "restored" ? result.value : null);
    accepted = (failure === null ? new Set<string>() : accepted).add(JSON.stringify(v.parse(draftsSchema, value).drafts));

    if (failure !== null) {
      setFailures(previous => previous.map(entry => entry.key === `roundup:drafts:${project}` ? { ...entry, retry: async () => (await retry())?.cause ?? null } : entry));

      return refuse({ operation: "retain", cause: failure === storageCopy.changed ? "changed" : "write" });
    }

    for (const revision of discarded) removed.delete(revision);
    report(null);

    return null;
  };

  const retire = (draft: Draft): Promise<DraftProblem | null> => {
    removed.add(draft.revision);
    hold(current().filter(entry => entry.revision !== draft.revision));

    return retain(draft);
  };

  const retain = (affected: Draft | null): Promise<DraftProblem | null> => {
    lastAffected = affected;

    return tracked(saving(null).then(problem => problem?.operation === "retain" && affected ? { ...problem, destination: affected.destination, revision: affected.revision } : problem));
  };

  const retry = async (): Promise<DraftProblem | null> => {
      await retaining.onIdle();
      const failure = await storage.refresh();

      if (failure !== null) {
        report({ project, destination: null, revision: null, operation: "restore", cause: "unreadable" });
        setFailures(previous => [...previous.filter(entry => entry.key !== `roundup:drafts:${project}`), {
          key: `roundup:drafts:${project}`, cause: failure, retry: async () => (await retry())?.cause ?? null,
        }]);

        return reported;
      }

      if ((reported?.operation === "restore" || reported?.cause === "changed") && !restore()) return reported;

      return retain(current().find((draft) => draft.revision === reported?.revision) ?? null);
  };

  if (removed.size > 0) void retain(null);

  return {
    validate: (surface: string, schema: v.GenericSchema): DraftProblem | null => {
      schemas.set(surface, schema);
      const result = storage.restore();

      if (!incompatible && result.status === "restored") validateSaved(result.value.drafts);

      if (!incompatible) validateSaved(current().filter((draft) => draft.policy === "ordinary"));

      if (result.status === "failed" && !incompatible) {
        report({ project, destination: null, revision: null, operation: "restore", cause: result.cause });
      }

      return reported;
    },
    editor: (destination: Destination) => {
      setEditors(previous => [...previous, destination]);

      return () => setEditors(previous => previous.filter(entry => entry !== destination));
    },
    recoverable: (): Draft[] => {
      const open = editors();
      const broken = flagged() !== null;

      return listed(draft => draft.status !== "draft" || broken || !open.some(destination => sameDestination(destination, draft.destination)));
    },
    list: (keep?: (draft: Draft) => boolean): Draft[] => {
      return listed(keep);
    },
    problem: (): DraftProblem | null => {
      return flagged();
    },
    edit: (target: Destination, value: Draft["value"], caret: Draft["selection"], policy: Draft["policy"], replaces?: string | null): RetainedDraft => {
      const draft: Draft = structuredClone({
        revision: crypto.randomUUID(), destination: target, value, selection: caret, policy, status: "draft",
      });

      const replaced = replacedBy(target, replaces);

      for (const previous of current().filter(replaced)) removed.add(previous.revision);

      hold([...current().filter((previous) => !replaced(previous)), draft]);
      const retained = retain(draft);

      return { draft: structuredClone(draft), retained };
    },
    setSelection: async (revision: string, selection: Draft["selection"]): Promise<DraftProblem | null> => {
      const draft = current().find(entry => entry.revision === revision);

      if (!draft) return reported;
      const next = { ...draft, selection: structuredClone(selection) };
      hold(current().map(entry => entry === draft ? next : entry));

      return retain(next);
    },
    submit: async (revision: string): Promise<{ draft: Draft; problem: DraftProblem | null } | null> => {
      const draft = current().find((entry) => entry.revision === revision);

      if (!draft || (draft.status !== "draft" && draft.status !== "failed")) return null;

      const next: Draft = { ...draft, status: "pending" };
      hold(current().map(entry => entry === draft ? next : entry));
      const snapshot = structuredClone(next);

      return { draft: snapshot, problem: await retain(next) };
    },
    settle: async (revision: string, outcome: "acknowledged" | "failed" | "unknown"): Promise<DraftProblem | null> => {
      const draft = current().find((entry) => entry.revision === revision);

      if (!draft || draft.status === "draft") return reported;

      if (outcome === "acknowledged") return retire(draft);
      hold(current().map(entry => entry === draft ? { ...entry, status: outcome } : entry));

      return retain(draft);
    },
    discard: async (revision: string): Promise<DraftProblem | null> => {
      const draft = current().find((entry) => entry.revision === revision);

      return draft ? retire(draft) : reported;
    },
    retry,
  };
};
