import { createEffect, createMemo, createSignal, untrack } from "solid-js";
import type { Found } from "@contracts/search/Found";
import type { SearchHit } from "@contracts/search/SearchHit";
import type { ProjectCalls } from "../app/seam";

export const MIN_QUERY = 2;

export const SHOWN_HITS = 20;

const QUIET_MS = 150;

export const foundValue = (hit: SearchHit): string => `found:${hit.kind}:${hit.id}`;

type Answer = { key: string } & ({ found: Found } | { cause: string });

export const createTextSearch = (app: Pick<ProjectCalls, "rpc">, query: () => string | null) => {
  const trimmed = createMemo(() => query()?.trim() ?? "");
  const asking = () => [...trimmed()].length >= MIN_QUERY;
  const [tries, setTries] = createSignal("");
  const key = createMemo(() => `${tries()}:${trimmed()}`);
  const [answer, setAnswer] = createSignal<Answer | null>(null);
  const [dismissed, setDismissed] = createSignal("");
  const [slow, setSlow] = createSignal("");

  createEffect(key, asked => {
    if (!untrack(asking)) return;

    const words = untrack(trimmed);
    const timer = setTimeout(() => { setSlow(asked); }, QUIET_MS);
    const settle = (reply: Answer): void => { if (untrack(key) === asked) setAnswer(reply); };

    app.rpc("search.find", { query: words }).then(
      found => { settle({ key: asked, found }); },
      (thrown: Error) => { settle({ key: asked, cause: thrown.message }); },
    ).finally(() => { clearTimeout(timer); });

    return () => { clearTimeout(timer); };
  });

  const current = (): Answer | null => {
    const reply = answer();

    return asking() && reply?.key === key() ? reply : null;
  };

  const found = () => {
    const reply = current();

    return reply && "found" in reply ? reply.found : null;
  };

  const awaiting = () => asking() && current() === null;

  return {
    hits: (): SearchHit[] => found()?.hits.slice(0, SHOWN_HITS) ?? [],
    more: () => found()?.more === true,
    awaiting,
    searching: () => awaiting() && slow() === key(),
    failure: () => {
      const reply = current();

      return reply && "cause" in reply && dismissed() !== reply.key ? reply.cause : null;
    },
    retry: () => { setDismissed(""); setTries(crypto.randomUUID()); },
    dismiss: () => { setDismissed(key()); },
  };
};
