import { createSignal } from "solid-js";
import type { Accessor } from "solid-js";
import type { BoardItem } from "@contracts/board/BoardItem";
import type { BoardOp } from "@contracts/board/BoardOp";
import type { ConnectedProject } from "../state/connectedProject";
import { createBoardClient, type BoardClient } from "./client";
import { copy } from "./copy";
import { diffElements, type BoardElement } from "./excalidraw";

export type BoardSession = {
  home: string;
  client: BoardClient;
  items(): readonly BoardItem[];
  revision(): number;
  notice: Accessor<string>;
  say(text: string): void;
  load(onItems?: (items: readonly BoardItem[]) => void): Promise<void>;
  applyElements(elements: readonly BoardElement[], user: string, nameOf: (id: string) => string, resync: (items: readonly BoardItem[]) => void): Promise<void>;
  heartbeat(acting: boolean): void;
};

const byProject = new WeakMap<ConnectedProject, Map<string, BoardSession>>();

const applyLocally = (items: readonly BoardItem[], ops: readonly BoardOp[], user: string): BoardItem[] => {
  const next = items.map(item => ({ ...item }));

  for (const op of ops) {
    if (op.op === "add") {
      next.push({ ...op.item, owner: op.item.owner ?? { kind: "user", id: user, parent: null } });

      continue;
    }

    if (op.op === "delete") {
      const at = next.findIndex(item => item.id === op.id);

      if (at >= 0) next.splice(at, 1);

      continue;
    }

    const found = next.find(item => item.id === op.id);

    if (!found) continue;

    if (op.op === "move") {
      found.x = op.x;
      found.y = op.y;
    } else if (op.op === "lock") {
      found.locked_by = { kind: "user", id: user, parent: null };
    } else if (op.op === "unlock") {
      delete found.locked_by;
      delete found.locked_at;
    }
  }

  return next;
};

const makeSession = (connected: ConnectedProject, home: string): BoardSession => {
  const client = createBoardClient(connected.app, connected.events);
  const [notice, setNotice] = createSignal("");
  let items: BoardItem[] = [];
  let revision = 0;
  let timer: ReturnType<typeof setTimeout> | undefined;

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
      onItems?.(items);
    } catch {
      say(copy.editFailed);
    }
  };

  const sendEdit = async (ops: BoardOp[]) => {
    try {
      const result = await client.edit({ home, expectedRevision: revision, ops });

      revision = result.revision;
    } catch {
      try {
        const fresh = await client.read({ home });

        revision = fresh.revision;

        const retry = await client.edit({ home, expectedRevision: revision, ops });

        revision = retry.revision;
      } catch {
        say(copy.editFailed);
      }
    }
  };

  const applyElements = async (
    elements: readonly BoardElement[],
    user: string,
    nameOf: (id: string) => string,
    resync: (loaded: readonly BoardItem[]) => void,
  ) => {
    const { ops, refusedBy } = diffElements(items, elements, user);

    if (refusedBy !== null) {
      say(copy.refusedLocked(nameOf(refusedBy)));
      resync(items);

      return;
    }

    if (ops.length === 0) return;

    const lockedCount = ops.filter(op => op.op === "lock").length;
    const unlockedCount = ops.filter(op => op.op === "unlock").length;

    if (lockedCount > 0) say(copy.keptLocked(lockedCount));
    else if (unlockedCount > 0) say(copy.releasedLock);

    items = applyLocally(items, ops, user);
    await sendEdit(ops);
  };

  const heartbeat = (acting: boolean) => {
    void client.presence({ home, holding: [], acting: acting ? "drawing" : null }).catch(() => {
      say(copy.editFailed);
    });
  };

  return {
    home,
    client,
    items: () => items,
    revision: () => revision,
    notice,
    say,
    load,
    applyElements,
    heartbeat,
  };
};

export const boardSession = (connected: ConnectedProject, home: string): BoardSession => {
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
