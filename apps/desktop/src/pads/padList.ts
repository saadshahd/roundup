import { plainFailure } from "../app/refusalCopy";
import { createEffect, createMemo, createSignal, createStore, flush, onCleanup, reconcile, untrack, type Accessor } from "solid-js";
import type { PadRow } from "@contracts/pad/PadRow";
import { sharedPerProject } from "../state/connectedProject";
import type { ConnectedProject } from "../state/connectedProject";

export type PadList = {
  pads: Accessor<readonly PadRow[]>;
  loaded: Accessor<boolean>;
  failure: Accessor<string | null>;
  reload: (landing?: Landing) => Promise<void>;
  settled: () => Promise<void>;
};

export type Landing = (update: () => Promise<void>) => Promise<void>;

const reordered = (before: readonly PadRow[], after: readonly PadRow[]) => {
  const kept = new Set(after.map(pad => pad.incarnation));
  const known = new Set(before.map(pad => pad.incarnation));
  const was = before.flatMap(pad => kept.has(pad.incarnation) ? [pad.incarnation] : []);
  const now = after.flatMap(pad => known.has(pad.incarnation) ? [pad.incarnation] : []);

  return was.some((incarnation, at) => incarnation !== now[at]);
};

const createPadList = (connected: ConnectedProject): PadList => {
  const [shelf, setShelf] = createStore<PadRow[]>([]);

  const [rows, setRows] = createSignal<PadRow[] | undefined>(undefined, { equals: false });
  const [failure, setFailure] = createSignal<string | null>(null);
  let reading = true;
  let landing: Landing | undefined;
  const waiting: (() => void)[] = [];

  const answered = () => {
    reading = false;

    for (const resolve of waiting.splice(0)) resolve();
  };

  const [asked, ask] = createSignal(0);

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

  const reload = async (landed?: Landing) => {
    await Promise.resolve();
    landing = landed;
    reading = true;
    ask(count => count + 1);
    await settled();
  };

  const named = new Set<string>();

  const patch = (name: string) => {
    if (named.has(name)) return;

    named.add(name);

    const patched = (async () => {
      await Promise.resolve();
      named.delete(name);

      if (reading) await new Promise<void>((resolve) => { waiting.push(resolve); });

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

  onCleanup(
    connected.events.subscribe((event) => {
      if (event.name === "pad.deleted") {
        setShelf((draft) => { reconcile(draft.filter((pad) => pad.name !== event.data.name), "incarnation")(draft); });
        setRows(shelf);
      } else if (event.name === "pad.changed") patch(event.data.name);
    }),
  );

  return { pads: () => rows() ?? [], loaded: () => rows() !== undefined, failure, reload, settled };
};

export const usePadList = sharedPerProject(createPadList);
