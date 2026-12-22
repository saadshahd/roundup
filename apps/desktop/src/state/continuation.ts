import { createMemo, createSignal, refresh } from "solid-js";
import type { Accessor } from "solid-js";
import type { RailNode } from "@contracts/agent/RailNode";
import type { ContinuationAction } from "@contracts/message/ContinuationAction";
import type { ResumeWorkParams } from "@contracts/message/ResumeWorkParams";
import type { AppSeam } from "../app/seam";
import { isDoor } from "./doorNode";

type Seen = { keys: ReadonlyMap<string, string>; open: ReadonlyMap<string, readonly ContinuationAction[]>; failure: Error | null };

type Failed = { cause: Error; door: string | undefined };

export type Tally = { resumed: number; failed: number };

const none: Tally = { resumed: 0, failed: 0 };

export const sum = (tallies: readonly Tally[]): Tally => tallies.reduce((total, each) => ({ resumed: total.resumed + each.resumed, failed: total.failed + each.failed }), none);

const unread: Seen = { keys: new Map(), open: new Map(), failure: null };

const readable = (nodes: readonly RailNode[]): ReadonlyMap<string, string> => new Map(nodes.flatMap(node =>
  isDoor(node) && node.attempt !== null && node.terminal_id !== null && (node.status?.kind === "idle" || node.status?.kind === "done") ? [[node.id, `${node.attempt}/${node.status_revision}`] as const] : []));

const sameKeys = (a: ReadonlyMap<string, string>, b: ReadonlyMap<string, string>) => a.size === b.size && [...a].every(([id, key]) => b.get(id) === key);

export const createContinuation = (app: AppSeam, project: string, nodes: Accessor<readonly RailNode[]>, live: Accessor<boolean>) => {
  const doors = createMemo(() => live() ? readable(nodes()) : new Map<string, string>(), { equals: sameKeys });

  const [seen, setSeen] = createSignal(async (known: Seen): Promise<Seen> => {
    const wanted = doors();

    try {
      const entries = await Promise.all([...wanted].map(async ([id, key]) => {
        if (known.keys.get(id) === key) return [id, known.open.get(id) ?? []] as const;

        const plan = await app.rpc("message.reconcileWork", { project, id });

        return [id, plan.actions.filter(action => action.decision === null)] as const;
      }));

      return { keys: wanted, open: new Map(entries), failure: null };
    } catch (thrown) {
      if (!(thrown instanceof Error)) throw thrown;

      return { ...known, failure: thrown };
    }
  }, { loadingValue: unread });

  const open = (id: string): readonly ContinuationAction[] => seen().failure === null ? seen().open.get(id) ?? [] : [];

  const agents = (): string[] => seen().failure === null ? [...seen().open].flatMap(([id, actions]) => actions.length > 0 ? [id] : []) : [];

  const [dismissed, setDismissed] = createSignal<ReadonlySet<string>>(new Set());
  const [busy, setBusy] = createSignal<ReadonlySet<string>>(new Set());
  const [failed, setFailed] = createSignal<ReadonlyMap<string, Failed>>(new Map());
  const requests = new Map<string, { identity: string; request: string }>();

  const requestFor = (id: string, actions: readonly ContinuationAction[]): ResumeWorkParams => {
    const identity = actions.map(action => action.id).join("\n");
    const earlier = requests.get(id);
    const request = earlier?.identity === identity ? earlier.request : crypto.randomUUID();
    const [only] = actions;

    requests.set(id, { identity, request });

    return only !== undefined && actions.length === 1 ? { project, id, request, action: only.id } : { project, id, request };
  };

  const handled = (id: string) => setSeen(previous => ({ ...previous, open: new Map(previous.open).set(id, []) }));

  const resume = async (id: string): Promise<Tally> => {
    const actions = open(id);

    if (actions.length === 0 || busy().has(id) || !live()) return none;

    setFailed(previous => new Map([...previous].filter(([each]) => each !== id)));
    setBusy(previous => new Set(previous).add(id));

    try {
      const answer = await app.rpc("message.resumeWork", requestFor(id, actions));

      requests.delete(id);
      handled(id);

      return answer.decision === null ? none : { resumed: 1, failed: 0 };
    } catch (thrown) {
      if (!(thrown instanceof Error)) throw thrown;

      setFailed(previous => new Map(previous).set(id, { cause: thrown, door: doors().get(id) }));

      return { resumed: 0, failed: 1 };
    } finally {
      setBusy(previous => new Set([...previous].filter(each => each !== id)));
    }
  };

  const resumeAll = async (): Promise<Tally> => sum(await Promise.all(agents().map(resume)));

  return {
    count: () => agents().length,
    shown: (id: string) => open(id).some(action => !dismissed().has(action.id)),
    busy: (id: string) => busy().has(id),
    failure: (id: string): Error | null => {
      const last = failed().get(id);

      return last !== undefined && last.door === doors().get(id) ? last.cause : null;
    },
    readFailure: (): Error | null => seen().failure,
    reread: () => { refresh(seen); },
    resume,
    resumeAll,
    dismiss: (id: string) => setDismissed(previous => new Set([...previous, ...open(id).map(action => action.id)])),
  };
};

export type Continuation = ReturnType<typeof createContinuation>;
