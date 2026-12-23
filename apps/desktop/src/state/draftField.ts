import { createMemo, createSignal } from "solid-js";
import * as v from "valibot";
import type { Applied } from "../app/pending";
import type { draftStorage } from "./storage";

type Drafts = ReturnType<typeof draftStorage>;

type Destination = Parameters<Drafts["edit"]>[0];

type Draft = ReturnType<Drafts["list"]>[number];

type Stored = Parameters<Drafts["edit"]>[1];

type Caret = Parameters<Drafts["edit"]>[2];

const NO_REPLY_MS = 15_000;

export const withinReply = <R>(call: () => Promise<R>, failed?: NonNullable<Parameters<Promise<R>["then"]>[1]>): Promise<R | null> => new Promise((resolve, reject) => {
  const timer = setTimeout(() => resolve(null), NO_REPLY_MS);

  void call().then(answer => {
    clearTimeout(timer);
    resolve(answer);
  }, failed ?? (reason => {
    clearTimeout(timer);
    reject(reason);
  }));
});

export type Sent<R> = { kind: "applied"; result: R } | { kind: "refused"; error: Error } | { kind: "unknown" } | { kind: "skipped" };

const sameCaret = (a: Caret, b: Caret): boolean =>
  a === b || (a !== null && b !== null && a.start === b.start && a.end === b.end && a.direction === b.direction);

const sameValue = (a: Stored, b: Stored): boolean => {
  const keys = Object.keys(a);

  return keys.length === Object.keys(b).length && keys.every(key => {
    const left = a[key];
    const right = b[key];

    return Array.isArray(left) && Array.isArray(right) ? left.length === right.length && left.every((item, index) => item === right[index]) : left === right;
  });
};

export const createDraftField = <Value extends Stored>(drafts: Drafts, destination: Destination, schema: v.GenericSchema<unknown, Value>, from?: { revision: string }) => {
  const inDestination = (draft: Draft) => draft.destination.surface === destination.surface
    && draft.destination.object === destination.object && draft.destination.recipient === destination.recipient;

  const newest = (own: Draft[], revision: string | undefined) => own.find(draft => draft.revision === revision) ?? own.at(-1);

  const [followed, follow] = createSignal(from?.revision, { ownedWrite: true });

  const [owned, setOwned] = createSignal<ReadonlySet<string>>(new Set<string>(), { ownedWrite: true });

  const latest = createMemo(() => newest(drafts.list(inDestination), followed()));

  const parse = (draft: Draft | undefined) => v.safeParse(schema, draft?.value);

  const value = createMemo(() => parse(latest()));

  const recovered = () => {
    const draft = latest();

    return draft !== undefined && !owned().has(draft.revision);
  };

  let followedNow = from?.revision;
  let ownedNow: ReadonlySet<string> = new Set();
  let wrote: Draft | undefined;
  let retaining: ReturnType<Drafts["edit"]>["retained"] = Promise.resolve(null);

  const now = () => {
    const listed = drafts.list(inDestination);
    const pending = wrote;

    if (pending && listed.some(draft => draft.revision === pending.revision)) wrote = undefined;
    const draft = newest(wrote ? [...listed, wrote] : listed, followedNow);

    return { draft, recovered: draft !== undefined && !ownedNow.has(draft.revision) };
  };

  const own = (revision: string) => {
    ownedNow = new Set(ownedNow).add(revision);
    setOwned(ownedNow);
  };

  const select = (caret: Caret) => {
    const { draft } = now();

    if (!draft || sameCaret(draft.selection, caret)) return;

    if (wrote?.revision === draft.revision) wrote = { ...wrote, selection: structuredClone(caret) };
    void drafts.setSelection(draft.revision, caret);
  };

  const keep = (next: Value, caret: Caret): Draft => {
    const { draft, recovered: recovering } = now();
    const read = parse(draft);

    if (draft && read.success && sameValue(read.output, next)) {
      if (draft.status === "draft" && !recovering && !sameCaret(draft.selection, caret)) select(caret);

      return draft;
    }

    const { draft: written, retained } = drafts.edit(destination, next, caret, "ordinary", draft?.status === "draft" ? draft.revision : null);

    retaining = retained;
    wrote = written;
    own(written.revision);
    followedNow = written.revision;
    follow(written.revision);

    return written;
  };

  const save = () => {
    const { draft } = now();

    if (draft) own(draft.revision);
  };

  const send = async <R>(call: () => Promise<Applied<R>>): Promise<Sent<R>> => {
    const { draft, recovered: recovering } = now();

    if (!draft || recovering) return { kind: "skipped" };
    const submitted = await drafts.submit(draft.revision);

    if (!submitted) return { kind: "skipped" };
    const { revision } = submitted.draft;

    const reply = await withinReply(call, reason => reportError(reason));

    void drafts.settle(revision, reply?.kind === "applied" ? "acknowledged" : reply?.kind === "refused" ? "failed" : "unknown");
    const outcome: Sent<R> = reply === null ? { kind: "unknown" } : reply.kind === "applied" ? { kind: "applied", result: reply.value } : { kind: "refused", error: reply.error };

    return outcome;
  };

  const discard = () => {
    const { draft } = now();

    wrote = undefined;

    return draft ? drafts.discard(draft.revision) : Promise.resolve(null);
  };

  const retained = () => retaining;

  return { draft: latest, value, recovered, keep, select, save, send, discard, retained };
};
