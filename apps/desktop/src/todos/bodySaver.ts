import { plainFailure } from "../app/refusalCopy";
import { debounce } from "@solid-primitives/scheduled";
import { runWithOwner } from "solid-js";
import { applying, SAVE_PAUSE_MS, type Applied } from "../app/pending";
import type { Sent } from "../state/draftField";
import { copy } from "./copy";

export type Saving = { of: object; expected: number | null; busy: boolean };

type Draft = {
  save: () => void;
  send: (call: () => Promise<Applied<void>>) => Promise<Sent<void>>;
  draft: () => { status: string } | undefined;
  retained: () => Promise<object | null>;
  discard: () => Promise<object | null>;
};

export const createBodySaver = (config: {
  form: { base: string; expected_change: number | null };
  read: () => string;
  props: { commit: (text: string, expectedChange: number) => Promise<void>; latest?: (() => Promise<number | null>) | undefined; onSaved?: (() => void) | undefined };
  draft: Draft;
  retain: () => void;
  open: () => boolean;
  alive: () => boolean;
  report: (message: string | null) => void;
  track: (saving: Saving) => void;
  recovered: boolean;
}) => {
  const { form, read, props, draft, retain, open, alive, report, track, recovered } = config;
  let saved = form.base;
  let expected = form.expected_change;
  let inflight: Promise<void> | undefined;
  let dirty = false;
  let unsent: string | undefined;

  const landed = () => { report(null); props.onSaved?.(); };

  const run = async (): Promise<void> => {
    if (!open() || !alive() || expected === null) return;

    if (inflight) {
      dirty = true;

      return;
    }

    const value = read();
    const was = expected;

    if (value === saved || value === unsent) return;

    track({ of: form, expected, busy: true });
    inflight = (async () => {
      retain();
      draft.save();
      const sent = await draft.send(() => applying(() => props.commit(value, was)));

      if (!alive()) return;

      unsent = sent.kind === "applied" ? undefined : value;

      if (sent.kind === "applied") {
        saved = value;
        landed();
        expected = (await props.latest?.().catch(() => null)) ?? expected;
      } else if (sent.kind === "refused" || sent.kind === "unknown") report(sent.kind === "refused" ? plainFailure(sent.error) : copy.draftStatus.unknown);
    })();

    await inflight;
    inflight = undefined;

    if (dirty) {
      dirty = false;
      await run();
    }

    track({ of: form, expected, busy: inflight !== undefined });
  };

  // An editor binds inside an effect, which allows no cleanup; `alive` and `open` end a pause that outlives the edit.
  const pause = runWithOwner(null, () => debounce(() => void run(), SAVE_PAUSE_MS));

  const abandon = async () => {
    if (recovered || draft.draft()?.status !== "draft") return;

    if (await draft.retained() === null) await draft.discard();
  };

  const revert = async () => {
    pause.clear();
    await inflight;
    void abandon();
    const was = expected;

    if (saved === form.base || was === null || !alive()) return;
    const sent = await applying(() => props.commit(form.base, was));

    if (!alive()) return;

    if (sent.kind === "applied") landed();
    else report(sent.kind === "refused" ? plainFailure(sent.error) : copy.draftStatus.unknown);
  };

  return {
    schedule: pause,
    revert,
    settled: async () => {
      pause.clear();
      await inflight;

      return { saved, expected };
    },
  };
};
