import { createSignal } from "solid-js";
import type { Accessor } from "solid-js";
import type { PresentActor } from "@contracts/board/PresentActor";
import type { BoardItem } from "@contracts/board/BoardItem";
import type { ConnectedProject } from "../state/connectedProject";
import { createBoardClient, type BoardClient } from "./client";
import { boardAgentOf, boardAgentStarter } from "./boardAgent";
import { createNotes, type NoteStore } from "./notes";
import { isRunning } from "../state/rail";
import { copy } from "./copy";
import { createPolish } from "./polish";
import { diffElements, type BoardElement, type CanvasOp } from "./excalidraw";

export type BoardSession = {
  home: string;
  client: BoardClient;
  items(): readonly BoardItem[];
  revision(): number;
  notice: Accessor<string>;
  say(text: string): void;
  load(onItems?: (items: readonly BoardItem[]) => void): Promise<void>;
  applyElements(
    changed: readonly BoardElement[],
    user: string,
    nameOf: (id: string) => string,
    resync: () => void,
  ): Promise<void>;
  heartbeat(acting: boolean): void;
  answering: Accessor<readonly PresentActor[]>;
  polished: Accessor<boolean>;
  polishing: Accessor<boolean>;
  notes: NoteStore;
  deliver(text: string): Promise<{ id: string; name: string } | null>;
  startPolish(rough: readonly BoardItem[], text: string): Promise<void>;
  undoPolish(): Promise<void>;
  present: Accessor<readonly PresentActor[]>;
  refreshPresence(): Promise<void>;
};

const byProject = new WeakMap<ConnectedProject, Map<string, BoardSession>>();

const applyLocally = (
  items: readonly BoardItem[],
  ops: readonly CanvasOp[],
  user: string,
): BoardItem[] => {
  const next = items.map((item) => ({ ...item }));

  for (const op of ops) {
    if (op.op === "add") {
      next.push({
        ...op.item,
        owner: op.item.owner ?? { kind: "user", id: user, parent: null },
      });

      continue;
    }

    if (op.op === "delete") {
      const at = next.findIndex((item) => item.id === op.id);

      if (at >= 0) next.splice(at, 1);

      continue;
    }

    const found = next.find((item) => item.id === op.id);

    if (!found) continue;

    if (op.op === "update") {
      found.element = op.element;
    } else if (op.op === "lock") {
      found.locked_by = { kind: "user", id: user, parent: null };
    } else if (op.op === "unlock") {
      delete found.locked_by;
      delete found.locked_at;
    }
  }

  return next;
};

const makeSession = (
  connected: ConnectedProject,
  home: string,
): BoardSession => {
  const client = createBoardClient(connected.app, connected.events);
  const [notice, setNotice] = createSignal("");
  const [present, setPresent] = createSignal<readonly PresentActor[]>([]);
  let items: BoardItem[] = [];
  let revision = 0;
  let timer: ReturnType<typeof setTimeout> | undefined;
  const [answering, setAnswering] = createSignal<readonly PresentActor[]>([]);

  const say = (text: string) => {
    setNotice(text);

    if (timer) clearTimeout(timer);

    timer = setTimeout(() => {
      setNotice("");
      timer = undefined;
    }, 3400);
  };

  const load = async (onItems?: (loaded: readonly BoardItem[]) => void) => {
    try {
      const board = await client.read({ home });

      items = board.items;
      revision = board.revision;
      polish.settle(items);
      onItems?.(items);
    } catch {
      say(copy.editFailed);
    }
  };

  const refreshPresence = async () => {
    try {
      const { actors } = await client.readPresence({ home });

      setPresent(actors);
      setAnswering(
        actors.filter(
          (actor) =>
            actor.actor.kind === "agent" &&
            actor.acting === "answering" &&
            actor.holding.length > 0,
        ),
      );

      polish.presence(actors);
    } catch {
      setPresent([]);
      setAnswering([]);
    }
  };

  const sendEdit = async (ops: CanvasOp[]) => {
    try {
      const result = await client.edit({
        home,
        expectedRevision: revision,
        ops,
      });

      revision = result.revision;
    } catch {
      try {
        const fresh = await client.read({ home });

        revision = fresh.revision;

        const retry = await client.edit({
          home,
          expectedRevision: revision,
          ops,
        });

        revision = retry.revision;
      } catch {
        say(copy.editFailed);
      }
    }
  };

  const applyElements = async (
    changed: readonly BoardElement[],
    user: string,
    nameOf: (id: string) => string,
    resync: () => void,
  ) => {
    const { ops, refusedBy } = diffElements(items, changed, user);

    if (refusedBy !== null) {
      say(copy.refusedLocked(nameOf(refusedBy)));
      resync();

      return;
    }

    if (ops.length === 0) return;

    const lockedCount = ops.filter((op) => op.op === "lock").length;
    const unlockedCount = ops.filter((op) => op.op === "unlock").length;

    if (lockedCount > 0) say(copy.keptLocked(lockedCount));
    else if (unlockedCount > 0) say(copy.releasedLock);

    polish.clearUndo();
    items = applyLocally(items, ops, user);
    await sendEdit(ops);
  };

  const heartbeat = (acting: boolean) => {
    void client
      .presence({
        home,
        holding: polish.hold()?.ids ?? [],
        acting: polish.hold()?.acting ?? (acting ? "drawing" : null),
      })
      .catch(() => {
        say(copy.editFailed);
      });
  };

  const start = boardAgentStarter(connected, home);

  const ownAgent = () => {
    const id = boardAgentOf(home);
    const node = connected.rail.nodes.find(candidate => candidate.id === id);

    return node && isRunning(node, connected.rail.exitOf(node)) ? node : null;
  };

  const deliver = async (text: string) => {
    try {
      const node = ownAgent() ?? (await start());

      await connected.app.rpc("agent.prompt", { id: node.id, text });

      return { id: node.id, name: node.name };
    } catch {
      return null;
    }
  };

  const polish = createPolish({
    client,
    home,
    say,
    items: () => items,
    deliver,
    heartbeat: () => heartbeat(false),
    send: async (ops) => {
      items = applyLocally(items, ops, "you");
      await sendEdit(ops);
    },
    reload: () => load(),
  });

  return {
    home,
    client,
    answering,
    polished: polish.polished,
    polishing: polish.working,
    notes: createNotes(),
    deliver,
    startPolish: polish.start,
    undoPolish: polish.undo,
    items: () => items,
    revision: () => revision,
    notice,
    say,
    load,
    applyElements,
    heartbeat,
    present,
    refreshPresence,
  };
};

export const boardSession = (
  connected: ConnectedProject,
  home: string,
): BoardSession => {
  let map = byProject.get(connected);

  if (!map) {
    map = new Map();
    byProject.set(connected, map);
  }

  let session = map.get(home);

  if (!session) {
    session = makeSession(connected, home);
    map.set(home, session);
  }

  return session;
};
