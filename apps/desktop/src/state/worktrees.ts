import { isDoor } from "./doorNode";
import { createEffect, createSignal, onCleanup } from "solid-js";
import type { Accessor } from "solid-js";
import type { Worktree } from "@contracts/agent/Worktree";
import type { WorktreeState } from "@contracts/agent/WorktreeState";
import type { AppSeam, DaemonExit } from "../app/seam";
import { copy } from "./copy";
import { failureOf } from "../app/failureOf";
import type { RailState } from "./rail";
import type { Events } from "../app/events";

type Read = { failure: null; state: WorktreeState } | { failure: string };

type Entry = { identity: Worktree; read: Accessor<Read | undefined>; loading: () => boolean; refresh: () => Promise<Read>; apply: (state: WorktreeState) => void };

/** One visible Project owner; neither consumer can retain an entry across a recorded identity change. OC8788b: the Daemon holds each state and sends it as an `agent.worktreeState` event; the App asks once on first sight and never on a timer. */
export const createWorktreeState = (app: AppSeam, rail: RailState, events: Events, daemonExit: Accessor<DaemonExit | null>) => {
  const entries = new Map<string, Entry>();
  const [revision, changed] = createSignal(0, { ownedWrite: true });

  const current = (id: string) => {
    revision();

    return !daemonExit() ? entries.get(id) : undefined;
  };

  const openEntry = (id: string, identity: Worktree): Entry => {
    const [read, setRead] = createSignal<Read>();
    let latest!: Promise<Read>;
    let loading = false;

    const load = () => {
      loading = true;

      const request = latest = (async (): Promise<Read> => {
        let state!: WorktreeState;
        const failure = await failureOf(async () => { state = await app.rpc("agent.worktreeState", { id }); });

        return failure === null ? { failure, state } : { failure };
      })();

      void request.then(result => {
        loading = false;
        setRead(result);
      });
    };

    load();

    return { identity, read, loading: () => loading, apply: state => setRead({ failure: null, state }), refresh: () => {
      // Keep the request outcome available to its caller even after the entry is dropped.
      if (!loading) load();

      return latest;
    } };
  };

  const clear = () => {
    entries.clear();
    changed((value) => value + 1);
  };

  return {
    read: (id: string): Read | undefined => current(id)?.read(),
    /** U7371b: the Worktree is in main and holds nothing else; no Worktree or no collected state is never finished. */
    finished: (id: string): boolean => {
      const read = current(id)?.read();

      return read?.failure === null && read.state.integrated === true && !read.state.dirty && read.state.ahead === 0;
    },
    refresh: (id: string): Promise<Read> => {
      const entry = current(id);

      if (!entry) return Promise.resolve({ failure: copy.worktreeReadUnavailable });

      return entry.refresh();
    },
    /** Called once by the connected Project's rendered owner. */
    watch: (visible: Accessor<boolean>) => {
      // U5643c: Rail ownership changes independently of the coarse polling clock.
      // Only these fields are tracked; name/Status changes leave resources alone.
      createEffect(() => visible() && !daemonExit() ? rail.nodes.flatMap(node => {
        const worktree = isDoor(node) ? node.worktree : null;

        return worktree ? [{ id: node.id, path: worktree.path, branch: worktree.branch, base: worktree.base, adopted: worktree.adopted }] : [];
      }) : [], identities => {
        const live = new Set<string>();
        let replaced = false;

        for (const { id, path, branch, base, adopted } of identities) {
          live.add(id);
          const existing = entries.get(id);

          if (existing && existing.identity.path === path && existing.identity.branch === branch && existing.identity.base === base) continue;
          entries.set(id, openEntry(id, { path, branch, base, adopted }));
          replaced = true;
        }

        for (const id of entries.keys()) {
          if (live.has(id)) continue;
          entries.delete(id);
          replaced = true;
        }

        if (replaced) changed(value => value + 1);
      });
      onCleanup(events.subscribe(event => {
        if (event.name === "agent.worktreeState") entries.get(event.data.id)?.apply(event.data.state);
      }));
      onCleanup(clear);
    },
  };
};
