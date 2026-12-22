import { plainFailure } from "../app/refusalCopy";
import { createEffect, createSignal, onCleanup } from "solid-js";
import type { Ask } from "@contracts/ask/Ask";
import type { AskPart } from "@contracts/ask/AskPart";
import type { Target } from "@contracts/ask/Target";
import { outcomeOf, RpcError, type App, type AppSeam, type Project } from "../app/seam";
import type { SendParams } from "@contracts/ask/SendParams";
import type { PlacedPart } from "@contracts/ask/PlacedPart";
import type { RailNode } from "@contracts/agent/RailNode";
import type { Events } from "../app/events";
import * as v from "valibot";
import { storageSchema, storedValue } from "./storage";
import { copy } from "./copy";
import { hashProjects, withNamedProjects } from "./askTokens";
import { createPlacedWatch } from "./askPlaced";

export type AskEntry = { key: string; at?: number; text: string; parts: readonly AskPart[]; pending: boolean };

export type AskSubmission = SendParams & { submission: string };

export type AskOutcome =
  | { kind: "acknowledged"; submission: string; ask: Ask }
  | { kind: "refused"; submission: string; error: RpcError }
  | { kind: "unknown"; submission: string; message: string };

export type AskFailure = { id: number; message: string };

export type IntakeFailure = AskFailure & { kind: "refused" | "unknown"; submission: string; destination: string | null };

export type AsksState = {
  entries(): readonly AskEntry[];
  acknowledged(entry: AskEntry, index: number): boolean;
  load(): void;
  loadState(): "loading" | "ready" | "failed";
  send(request: AskSubmission): Promise<AskOutcome>;
  reconcile(submission: string): Promise<AskOutcome>;
  projects(): readonly Project[];
  workstreams(): readonly { value: string; label: string }[];
  place(text: string): Promise<readonly PlacedPart[]>;
  destination(entry: AskEntry, index: number): AskDestination | null;
  placed(listener: (end: { entry: AskEntry; index: number }) => void): () => void;
  pick(id: string, part: number, target: Target): Promise<string | null>;
  picking(id: string, part: number): boolean;
  pickFailure(id: string, part: number): string | undefined;
  failure(): string | null;
  listFailure(): AskFailure | null;
  intakeFailure(): IntakeFailure | null;
  partFailure(id: string, part: number): AskFailure | undefined;
  dismiss(failure: AskFailure): void;
};

export type AskDestination = { project: Project; local: boolean; nodes(): readonly RailNode[]; open(id: string): void };

const placing = (text: string): AskPart => ({ text, placement: { kind: "unclear", question: "", candidates: [] }, state: "placing" });

export const sendPlaced = async (
  app: Pick<App, "forProject">,
  active: AppSeam,
  open: readonly Project[],
  submission: string,
  parts: readonly PlacedPart[],
): Promise<Ask[]> => {
  const sent: Ask[] = [];

  for (const [index, part] of parts.entries()) {
    const { placement } = part;

    const owner = placement.kind === "unclear" || placement.kind === "extension" ? undefined : open.find(project => project.name === placement.project);
    const daemon = owner ? app.forProject(owner.path) : active;
    const id = `${submission}:${index}`;

    const request: SendParams = placement.kind === "routed"
      ? { text: part.text, submission: id, workstream: placement.workstream }
      : { text: part.text, submission: id, parts: [part] };

    if (placement.kind === "new" && placement.project) request.project = placement.project;

    sent.push(await daemon.rpc("ask.send", request));
  }

  return sent;
};

const acknowledgedSchema = storageSchema("roundup:ask-acknowledged", v.array(v.string()));

const partKey = (entry: Pick<AskEntry, "key" | "parts">, index: number): string => {
  const part = entry.parts[index];
  const placement = part?.placement;

  return JSON.stringify([entry.key, index, part?.text, placement?.kind, placement?.kind === "unclear" ? placement.question : placement?.kind === "extension" ? placement.extension : placement?.workstream]);
};

export type AskRouting = {
  app: Pick<App, "forProject">;
  open(): readonly Project[];
  nodes?(path: string): readonly RailNode[];
  show?(path: string, workstream: string): void;
};

const placeAll = async (app: AppSeam, routing: AskRouting | undefined, text: string) => {
  const open = routing?.open() ?? [];
  const projects = await Promise.all(open.map(async project => ({ name: project.name, tree: await routing!.app.forProject(project.path).rpc("rail.tree", null) })));

  return app.rpc("ask.place", { text, projects });
};

const partsOf = async (app: AppSeam, routing: AskRouting, captured: AskSubmission): Promise<readonly PlacedPart[] | undefined> => {
  if (captured.parts?.length) return captured.parts;
  const named = hashProjects(captured.text, routing.open().map(project => project.name));

  return captured.workstream || captured.project || named.length < 2 ? undefined : withNamedProjects(await placeAll(app, routing, captured.text), named);
};

const deliver = async (app: AppSeam, routing: AskRouting | undefined, captured: AskSubmission): Promise<Ask[]> => {
  const parts = routing && await partsOf(app, routing, captured);

  if (routing && parts) return sendPlaced(routing.app, app, routing.open(), captured.submission, parts);
  const open = routing?.open() ?? [];
  const fixed = captured.project ?? (captured.workstream ? undefined : hashProjects(captured.text, open.map(project => project.name))[0]);
  const owner = fixed ? open.find(project => project.name === fixed) : undefined;
  const request = fixed && !captured.project ? { ...captured, project: fixed } : captured;

  return [await (owner ? routing!.app.forProject(owner.path) : app).rpc("ask.send", request)];
};

type Outcome<T> = { ok: true; value: T } | { ok: false; message: string };

const call = async <T,>(run: () => Promise<T>): Promise<Outcome<T>> => {
  try {
    return { ok: true, value: await run() };
  } catch (error) {
    if (!(error instanceof Error)) throw error;

    return { ok: false, message: plainFailure(error) };
  }
};

const entryOf = (ask: Ask): AskEntry => ({ key: ask.id, at: Number(ask.at), text: ask.text, parts: ask.parts, pending: false });

export const createAsks = (app: AppSeam, events: Events, viewed?: { path: string; target(): string | null }, routing?: AskRouting): AsksState => {
  const storage = storedValue(`roundup:ask-acknowledged:${viewed?.path ?? ""}`, acknowledgedSchema);
  const [acknowledged, setAcknowledged] = createSignal<readonly string[]>(storage.read() ?? []);
  const [asks, setAsks] = createSignal<readonly Ask[]>([]);
  const [pending, setPending] = createSignal<readonly AskEntry[]>([]);
  const [picking, setPicking] = createSignal<ReadonlySet<string>>(new Set());
  const [pickFailures, setPickFailures] = createSignal<ReadonlyMap<string, AskFailure>>(new Map());
  const [listFailure, setListFailure] = createSignal<AskFailure | null>(null);
  const [intakeFailure, setIntakeFailure] = createSignal<IntakeFailure | null>(null);
  let sequence = 0;

  const fail = (message: string): AskFailure => ({ id: ++sequence, message });
  let loaded = false;
  const [loadState, setLoadState] = createSignal<"loading" | "ready" | "failed">("loading", { ownedWrite: true });
  const placedWatch = createPlacedWatch(entryOf);

  const upsert = (ask: Ask): void => {
    placedWatch.watch(ask);
    const invalid = new Set(ask.parts.flatMap((part, index) => part.state !== "typed" ? [partKey({ key: ask.id, parts: ask.parts }, index)] : []));
    // SAFETY: the updater below assigns it; flow analysis does not follow an assignment made inside a callback.
    let kept = undefined as string[] | undefined;

    setAcknowledged(all => {
      const next = all.filter(key => !invalid.has(key));

      if (next.length === all.length) return all;
      kept = next;

      return next;
    });

    if (kept) void storage.write(kept);

    setAsks((all) => [ask, ...all.filter((each) => each.id !== ask.id)].sort((a, b) => Number(b.at) - Number(a.at)));
  };

  onCleanup(events.subscribe((event) => {
    if (event.name === "ask.changed") upsert(event.data.ask);
  }));

  createEffect(() => {
    const target = viewed?.target();

    if (!target) return undefined;

    const keys = asks().flatMap(ask => ask.parts.flatMap((part, index) => {
      const destination = part.placement.kind === "unclear" || part.placement.kind === "extension" ? null : part.placement.workstream;

      return part.state === "typed" && destination === target ? [partKey({ key: ask.id, parts: ask.parts }, index)] : [];
    }));

    const next = [...new Set([...acknowledged(), ...keys])];

    return next.length === acknowledged().length ? undefined : next;
  }, next => {
    if (!next) return;

    setAcknowledged(next);
    void storage.write(next);
  });

  return {
    acknowledged: (entry, index) => !entry.pending && entry.parts[index]?.state === "typed" && acknowledged().includes(partKey(entry, index)),
    entries: () => [...pending(), ...asks().map(entryOf)],

    loadState,
    load: () => {
      if (loaded) return;

      loaded = true;
      setLoadState("loading");
      void call(() => app.rpc("ask.list", null)).then((result) => {
        if (!result.ok) {
          loaded = false;
          setLoadState("failed");
          setListFailure(fail(result.message));

          return;
        }

        setLoadState("ready");
        setListFailure(null);

        for (const ask of [...result.value].reverse()) upsert(ask);
      });
    },

    send: async (request) => {
      const captured = { ...request };
      const { text, submission } = captured;
      const key = submission;

      if (!captured.workstream) setPending((all) => [{ key, text, parts: [placing(text)], pending: true }, ...all.filter(entry => entry.key !== key)]);

      try {
        const sent = await deliver(app, routing, captured);
        const ask = sent[0];

        if (!ask) throw new Error(copy.askNoAcknowledgement);
        sent.forEach(upsert);

        setIntakeFailure(null);

        return { kind: "acknowledged", submission, ask };
      } catch (error) {
        const message = plainFailure(error instanceof Error ? error : new Error(String(error)));
        // INTERNAL and UNKNOWN_OUTCOME can follow committed intake; neither proves refusal.
        const refused = outcomeOf(error) === "failed";
        setIntakeFailure({ ...fail(message), kind: refused ? "refused" : "unknown", submission, destination: captured.workstream ?? null });

        if (refused && error instanceof RpcError) return { kind: "refused", submission, error };

        return { kind: "unknown", submission, message };
      } finally {
        setPending((all) => all.filter((entry) => entry.key !== key));
      }
    },

    reconcile: async (submission) => {
      try {
        const own = (ask: Ask): boolean => ask.submission === submission || (ask.submission?.startsWith(`${submission}:`) ?? false);
        const doors = routing ? [app, ...routing.open().map(project => routing.app.forProject(project.path))] : [app];
        const lists = await Promise.all(doors.map(door => door.rpc("ask.list", null)));
        const ask = lists.flat().find(own);

        if (ask) {
          upsert(ask);
          setIntakeFailure(null);

          return { kind: "acknowledged", submission, ask };
        }

        return { kind: "unknown", submission, message: copy.askNoAcknowledgement };
      } catch (error) {
        return { kind: "unknown", submission, message: plainFailure(error instanceof Error ? error : new Error(String(error))) };
      }
    },

    projects: () => routing?.open() ?? [],

    workstreams: () => (routing?.open() ?? []).flatMap(project => (routing!.nodes?.(project.path) ?? []).filter(node => node.kind === "workstream").map(node => ({ value: node.id, label: node.name }))),

    place: text => placeAll(app, routing, text),

    destination: (entry, index) => {
      const open = routing?.open() ?? [];
      const placement = entry.parts[index]?.placement;

      if (!routing || open.length < 2 || !placement) return null;

      const named = placement.kind === "unclear" || placement.kind === "extension" ? undefined : open.find(project => project.name === placement.project);
      const project = named ?? open.find(each => each.path === viewed?.path);

      if (!project) return null;

      const local = project.path === viewed?.path;

      return {
        project,
        local,
        nodes: () => routing.nodes?.(project.path) ?? [],
        open: (id) => {
          routing.show?.(project.path, id);
          const key = partKey(entry, index);

          if (!acknowledged().includes(key) && entry.parts[index]?.state === "typed") {
            const next = [...acknowledged(), key];
            setAcknowledged(next);
            void storage.write(next);
          }
        },
      };
    },

    placed: placedWatch.listen,
    pick: async (id, part, target) => {
      const key = `${id}:${part}`;

      setPicking((all) => new Set(all).add(key));

      const result = await call(() => app.rpc("ask.pick", { id, part, target }));

      setPicking((all) => {
        const next = new Set(all);
        next.delete(key);

        return next;
      });

      if (result.ok) {
        upsert(result.value);

        setPickFailures((all) => {
          const next = new Map(all);
          next.delete(key);

          return next;
        });
      } else {
        setPickFailures((all) => new Map(all).set(key, fail(result.message)));
      }

      return result.ok ? null : result.message;
    },

    picking: (id, part) => picking().has(`${id}:${part}`),
    pickFailure: (id, part) => pickFailures().get(`${id}:${part}`)?.message,
    failure: () => listFailure()?.message ?? intakeFailure()?.message ?? null,
    listFailure,
    intakeFailure,
    partFailure: (id, part) => pickFailures().get(`${id}:${part}`),

    dismiss: (target) => {
      if (listFailure()?.id === target.id) setListFailure(null);

      if (intakeFailure()?.id === target.id) setIntakeFailure(null);

      if ([...pickFailures().values()].some((each) => each.id === target.id)) {
        setPickFailures((all) => new Map([...all].filter(([, each]) => each.id !== target.id)));
      }
    },
  };
};
