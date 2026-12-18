import { createSignal } from "solid-js";
import type { Accessor } from "solid-js";
import type { BoardItem } from "@contracts/board/BoardItem";
import type { PresentActor } from "@contracts/board/PresentActor";
import type { BoardClient } from "./client";
import { copy } from "./copy";
import type { CanvasOp } from "./excalidraw";

const POLISH_MS = 120_000;

type Deps = {
  client: BoardClient;
  home: string;
  say(text: string): void;
  items(): readonly BoardItem[];
  deliver(text: string): Promise<{ id: string; name: string } | null>;
  heartbeat(): void;
  send(ops: CanvasOp[]): Promise<void>;
  reload(): Promise<void>;
};

export type Polish = {
  polished: Accessor<boolean>;
  working: Accessor<boolean>;
  hold(): { ids: string[]; acting: string } | null;
  start(rough: readonly BoardItem[], text: string): Promise<void>;
  settle(loaded: readonly BoardItem[]): void;
  presence(actors: readonly PresentActor[]): void;
  undo(): Promise<void>;
  clearUndo(): void;
};

type Pending = {
  agent: string;
  name: string;
  rough: BoardItem[];
  seen: boolean;
  stop(): void;
};

const YOU = { kind: "user" as const, id: "you", parent: null };

export const createPolish = (deps: Deps): Polish => {
  const [polished, setPolished] = createSignal(false);
  const [working, setWorking] = createSignal(false);
  let hold: { ids: string[]; acting: string } | null = null;
  let pending: Pending | null = null;
  let undo: { rough: BoardItem[]; clean: string[] } | null = null;

  const clearUndo = () => {
    undo = null;
    setPolished(false);
  };

  const release = () => {
    pending?.stop();
    pending = null;
    hold = null;
    setWorking(false);
    void deps.client
      .presence({ home: deps.home, holding: [], acting: null })
      .catch(() => deps.say(copy.editFailed));
  };

  return {
    polished,
    working,
    hold: () => hold,
    clearUndo,
    start: async (rough, text) => {
      release();
      clearUndo();
      hold = { ids: rough.map((item) => item.id), acting: "polishing" };
      setWorking(true);
      deps.heartbeat();

      const target = await deps.deliver(text);

      if (!target) {
        release();
        deps.say(copy.editFailed);

        return;
      }

      const agent = target.id;
      const name = target.name;

      const wait = setTimeout(() => {
        if (!pending) return;

        release();
        deps.say(copy.noReply(name));
      }, POLISH_MS);

      pending = {
        agent,
        name,
        rough: [...rough],
        seen: false,
        stop: () => clearTimeout(wait),
      };
    },
    settle: (loaded) => {
      if (!pending) return;

      const ids = new Set(loaded.map((item) => item.id));
      const known = new Set(pending.rough.map((item) => item.id));
      const agent = pending.agent;

      const clean = loaded.flatMap((item) =>
        !known.has(item.id) && item.owner?.id === agent ? [item.id] : [],
      );

      if (
        pending.rough.every((item) => !ids.has(item.id)) &&
        clean.length > 0
      ) {
        undo = { rough: pending.rough, clean };
        setPolished(true);
        release();
      }
    },
    presence: (actors) => {
      if (!pending) return;

      const agent = pending.agent;

      if (
        actors.some(
          (actor) => actor.actor.id === agent && actor.acting === "polishing",
        )
      ) {
        pending.seen = true;
      } else if (pending.seen) {
        const ended = pending;

        void deps.reload().then(() => {
          if (pending !== ended) return;

          release();
          deps.say(copy.polishRefused(ended.name));
        });
      }
    },
    undo: async () => {
      if (!undo) return;

      const { rough, clean } = undo;

      clearUndo();
      await deps.send([
        ...clean.map((id) => ({ op: "delete" as const, id })),
        ...rough.map((item) => ({
          op: "add" as const,
          item: { ...item, owner: YOU },
        })),
      ]);
    },
  };
};
