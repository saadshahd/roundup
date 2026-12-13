import { plainFailure } from "../app/refusalCopy";
import { createEffect, createMemo, createRoot, createSignal, createStore, flush, onCleanup, reconcile, runWithOwner, untrack, type Accessor } from "solid-js";
import type { PadRow } from "@contracts/pad/PadRow";
import { useConnectedProject } from "../state/connectedProject";
import type { ConnectedProject } from "../state/connectedProject";

/** The Project's Pads as `pad.list` last answered them. */
export type PadList = {
  pads: Accessor<readonly PadRow[]>;
  /** True once the newest `pad.list` has answered, so U38's empty line never flashes before it. */
  loaded: Accessor<boolean>;
  /** The message of the newest `pad.list` if it failed, until a later one succeeds. */
  failure: Accessor<string | null>;
  /** `landing` receives the one update that draws a changed order, and runs it however it likes (U8132d); a reply that keeps the order draws at once. */
  reload: (landing?: Landing) => Promise<void>;
  /** Joins the current read without issuing another RPC. */
  settled: () => Promise<void>;
};

/** Takes the update that draws the new order and resolves when its movement ends. */
export type Landing = (update: () => Promise<void>) => Promise<void>;

/** Whether the Pads both lists hold stand in another order. */
const reordered = (before: readonly PadRow[], after: readonly PadRow[]) => {
  const kept = new Set(after.map(pad => pad.incarnation));
  const known = new Set(before.map(pad => pad.incarnation));
  const was = before.flatMap(pad => kept.has(pad.incarnation) ? [pad.incarnation] : []);
  const now = after.flatMap(pad => known.has(pad.incarnation) ? [pad.incarnation] : []);

  return was.some((incarnation, at) => incarnation !== now[at]);
};

type Shared = { list: PadList; users: number; dispose: () => void };

const shared = new WeakMap<ConnectedProject, Shared>();

const open = (connected: ConnectedProject): Shared =>
  // The readers' count, not the first reader's owner, ends the list.
  runWithOwner(null, () => createRoot((dispose) => {
    // Each reply is reconciled by `incarnation`, so a read that changes one row leaves every other row untouched.
    const [shelf, setShelf] = createStore<PadRow[]>([]);

    // A reconcile keeps the array, so the signal, not the store, tells an observer of the whole list that a reply landed.
    const [rows, setRows] = createSignal<PadRow[] | undefined>(undefined, { equals: false });
    const [failure, setFailure] = createSignal<string | null>(null);
    let reading = true;
    let landing: Landing | undefined;
    const waiting: (() => void)[] = [];

    // A superseded read never answers, so `reading` ends only when the newest read has.
    const answered = () => {
      reading = false;

      for (const resolve of waiting.splice(0)) resolve();
    };

    // `reload` bumps `asked`: the newer read supersedes one still out, which never answers; `refresh` would wait for it to land first.
    const [asked, ask] = createSignal(0);

    // Equal replies still answer: a handler may return the same array twice.
    // read-guarded: the effect's `error` handler below shows the failure.
    const answer = createMemo(async () => {
      asked();

      return connected.app.rpc("pad.list", null);
    }, { equals: false });

    createEffect(answer, {
      effect: (reply) => {
        const draw = () => {
          setShelf((draft) => { reconcile(reply, "incarnation")(draft); });
          setRows(shelf);
          setFailure(null);
          answered();
        };

        const land = landing;

        landing = undefined;

        if (land && reordered(shelf, reply)) {
          void land(async () => { draw(); flush(); });

          return;
        }

        draw();
      },
      error: (thrown) => {
        if (!(thrown instanceof Error)) throw thrown;

        setFailure(plainFailure(thrown));
        answered();
      },
    });

    const patching = new Set<Promise<void>>();

    const settled = async () => {
      if (reading) await new Promise<void>((resolve) => { waiting.push(resolve); });

      while (patching.size > 0) await Promise.all(patching);
    };

    // The write of an event handler lands before the read it asks for; a burst waits one microtask and shares one read.
    const reload = async (landed?: Landing) => {
      await Promise.resolve();
      landing = landed;
      reading = true;
      ask(count => count + 1);
      await settled();
    };

    const named = new Set<string>();

    // RE8934a: a push reads the one row it names. A Pad the list does not hold, another creation under the name, or a failed read leaves the order to the Daemon: one `pad.list`.
    const patch = (name: string) => {
      if (named.has(name)) return;

      named.add(name);

      const patched = (async () => {
        await Promise.resolve();
        named.delete(name);

        // A list read already asked may answer after this row's read; it answers first, so it never overwrites the newer row.
        if (reading) await new Promise<void>((resolve) => { waiting.push(resolve); });

        // `reload` waits for every patch, so a patch that falls back to it leaves the set first or it would wait on itself.
        const fallback = () => {
          patching.delete(patched);

          return untrack(reload);
        };

        try {
          const row = await connected.app.rpc("pad.get", { name });
          const at = untrack(() => shelf.findIndex((pad) => pad.name === name));

          if (at < 0 || untrack(() => shelf[at]?.incarnation) !== row.incarnation) return await fallback();

          setShelf((draft) => { reconcile(row, "incarnation")(draft[at]); });
          setRows(shelf);
        } catch {
          await fallback();
        }
      })();

      patching.add(patched);
      void patched.finally(() => patching.delete(patched));
    };

    // An Event arrives outside every owner, so `reload` runs untracked.
    onCleanup(
      connected.events.subscribe((event) => {
        if (event.name === "pad.deleted") {
          setShelf((draft) => { reconcile(draft.filter((pad) => pad.name !== event.data.name), "incarnation")(draft); });
          setRows(shelf);
        } else if (event.name === "pad.changed") patch(event.data.name);
      }),
    );

    return { list: { pads: () => rows() ?? [], loaded: () => rows() !== undefined, failure, reload, settled }, users: 0, dispose };
  }));

/** One `pad.list`, patched by one `pad.get` per `pad.changed` and by removing the row on `pad.deleted`, serves the Shelf and every Rail row (U58, U18); it logs no Touch. The fetch and the subscription end with the last reader. */
export const usePadList = (): PadList => {
  const connected = useConnectedProject();
  const entry = shared.get(connected) ?? open(connected);

  shared.set(connected, entry);
  entry.users += 1;

  onCleanup(() => {
    entry.users -= 1;

    if (entry.users > 0) return;

    shared.delete(connected);
    entry.dispose();
  });

  return entry.list;
};
