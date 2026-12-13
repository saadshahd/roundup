import { createEffect, createSignal, onCleanup } from "solid-js";
import { failureOf } from "../app/failureOf";
import type { AppSeam } from "../app/seam";
import { copy } from "./copy";
import { createLate } from "./late";

export type RemoteChip =
  | { kind: "checking" }
  | { kind: "moved" }
  | { kind: "fetching" }
  | { kind: "fetched"; commits: number }
  | { kind: "failed"; cause: string };

export const wordsOf = (chip: RemoteChip): string => {
  switch (chip.kind) {
    case "checking": return copy.checkingRemote;
    case "moved": return copy.remoteMoved;
    case "fetching": return copy.remoteMoved;
    case "fetched": return copy.fetched(chip.commits);
    case "failed": return copy.remoteUnreachable;
  }
};

export const causeOf = (chip: RemoteChip): string => chip.kind === "failed" ? chip.cause.replace(/^[a-z_]+: /, "") : "";

export const createRemoteMain = (app: AppSeam, id: string, ready: () => boolean, fetched: () => void) => {
  const [state, setState] = createSignal<RemoteChip | null>(null);
  const late = createLate(() => state()?.kind === "checking");
  let open = true;
  let again: "read" | "fetch" = "read";
  let started = false;

  onCleanup(() => { open = false; });

  const run = async (call: "read" | "fetch") => {
    again = call;
    setState({ kind: call === "read" ? "checking" : "fetching" });
    let next: RemoteChip | null = null;

    const cause = await failureOf(async () => {
      if (call === "read") next = (await app.rpc("agent.remoteMain", { id })).kind === "moved" ? { kind: "moved" } : null;
      else next = { kind: "fetched", commits: (await app.rpc("agent.fetchRemoteMain", { id })).commits };
    });

    if (!open) return;
    setState(cause === null ? next : { kind: "failed", cause });

    if (cause === null && call === "fetch") fetched();
  };

  createEffect(ready, settled => {
    if (!settled || started) return;
    started = true;
    void run("read");
  });

  const chip = (): RemoteChip | null => {
    const now = state();

    return now?.kind === "checking" && !late() ? null : now;
  };

  return { chip, fetch: () => { void run("fetch"); }, retry: () => { void run(again); } };
};
