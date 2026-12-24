import { createSignal, onCleanup, untrack } from "solid-js";
import type { SearchHit } from "@contracts/search/SearchHit";
import type { ProjectCalls } from "../app/seam";
import { asksForWords, flatten, startsWord, wordsOf } from "./names";

export const SHOWN_HITS = 50;

const QUIET_MS = 150;

type State = "asking" | "answered" | "failed";

type Search = { query: string; state: State; hits: readonly SearchHit[]; more: boolean; loose: boolean; slow: boolean };

const NOTHING: Search = { query: "", state: "answered", hits: [], more: false, loose: true, slow: false };

export const thingOf = (hit: SearchHit): string => `${hit.kind}:${hit.id}`;

const stillHolds = (query: string) => {
  const words = wordsOf(query);

  return (hit: SearchHit): boolean => {
    const text = `${flatten(hit.title)}${flatten(hit.snippet)}`;

    return words.every(word => startsWord(text, word));
  };
};

const inPlacesOf = (shown: readonly SearchHit[], found: readonly SearchHit[]): SearchHit[] => {
  const fresh = new Map(found.map(hit => [thingOf(hit), hit]));
  const places = new Set(shown.map(thingOf));

  return [...shown.map(hit => fresh.get(thingOf(hit)) ?? hit), ...found.filter(hit => !places.has(thingOf(hit)))];
};

export const createTextSearch = (app: Pick<ProjectCalls, "rpc">, on: { keepsPlaces: () => boolean; answer: () => void }) => {
  const [search, setSearch] = createSignal<Search>(NOTHING);
  let turn = 0;
  let quiet: ReturnType<typeof setTimeout> | undefined;

  const drop = (): void => { turn += 1; clearTimeout(quiet); };

  const call = (query: string): void => {
    drop();
    const asked = turn;

    const settle = (change: (last: Search) => Partial<Search>): void => {
      if (asked !== turn) return;
      clearTimeout(quiet);
      setSearch(last => ({ ...last, slow: false, ...change(last) }));
      on.answer();
    };

    quiet = setTimeout(() => { setSearch(last => ({ ...last, slow: true })); }, QUIET_MS);
    app.rpc("search.find", { query, limit: SHOWN_HITS }).then(
      found => { settle(last => {
        const hits = on.keepsPlaces() ? inPlacesOf(last.hits, found.hits).slice(0, SHOWN_HITS) : found.hits;

        return { state: "answered", hits, more: found.more, loose: found.loose || found.hits.length === 0 };
      }); },
      () => { settle(() => ({ state: "failed" })); },
    );
  };

  onCleanup(drop);

  return {
    search,
    ask: (typed: string): void => {
      const query = typed.trim();

      if (!asksForWords(query)) {
        drop();
        setSearch({ ...NOTHING, query });

        return;
      }

      const last = untrack(search);

      setSearch({ query, state: "asking", hits: last.query !== "" && query.startsWith(last.query) ? last.hits.filter(stillHolds(query)) : [], more: false, loose: false, slow: false });
      call(query);
    },
    retry: (): void => {
      setSearch(last => ({ ...last, state: "asking" }));
      call(untrack(search).query);
    },
    stop: (): void => { drop(); setSearch(NOTHING); },
  };
};
