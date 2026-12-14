import { fireEvent, render, waitFor } from "@solidjs/testing-library";
import { expect } from "vitest";
import type { Actor } from "@contracts/Actor";
import type { BoardItem } from "@contracts/board/BoardItem";
import type { BoardOp } from "@contracts/board/BoardOp";
import type { PresenceParams } from "@contracts/board/PresenceParams";
import type { RailNode } from "@contracts/agent/RailNode";
import { connectProject, ConnectedProjectContext, type ConnectedProject } from "../state/connectedProject";
import { createFakeApp, type FakeApp } from "../testing/fakeApp";
import { USER, workstream, agent } from "../testing/nodes";
import { showEverything, withScopeRow } from "../testing/showEverything";
import { BoardCentre } from "./BoardCentre";
import { pullBoard } from "./open";
import { boardSession } from "./session";
import { resetBoardCanvas, useBoardCanvas, type BoardCanvasProps } from "./surface";
import type { BoardElement } from "./excalidraw";

export const HOME = "home";

export const AGENT_ID = "agy";

export const AGENT_NAME = "agy";

export const USER_ACTOR: Actor = { kind: "user", id: "you", parent: null };

export const AGENT_ACTOR: Actor = { kind: "agent", id: AGENT_ID, parent: HOME };

export type FakeBoard = {
  items: BoardItem[];
  revision: number;
  reads: number;
  edits: { home: string; expectedRevision: number; ops: BoardOp[] }[];
  presence: PresenceParams[];
};

export type FakeExcalidraw = {
  elements(): readonly BoardElement[];
  emitChange(elements: readonly BoardElement[]): void;
  emitPointer(button: "down" | "up"): void;
  sceneUpdates: number;
};

export const fakeBoard = (initial: BoardItem[] = []): FakeBoard => ({
  items: initial.map(item => ({ ...item, geometry: { ...item.geometry } })),
  revision: 1,
  reads: 0,
  edits: [],
  presence: [],
});

const applyFakeOp = (board: FakeBoard, op: BoardOp) => {
  if (op.op === "add") {
    board.items.push({ ...op.item, owner: op.item.owner ?? USER_ACTOR, geometry: { ...op.item.geometry } });

    return;
  }

  if (op.op === "move") {
    for (const item of board.items) if (item.id === op.id) {
      item.x = op.x;
      item.y = op.y;
    }

    return;
  }

  if (op.op === "delete") {
    board.items = board.items.filter(item => item.id !== op.id);

    return;
  }

  for (const item of board.items) if (item.id === op.id) {
    if (op.op === "lock") {
      item.locked_by = USER_ACTOR;
      item.locked_at = 1;
    } else {
      delete item.locked_by;
      delete item.locked_at;
    }
  }
};

export const emitChanged = (app: FakeApp, home: string = HOME) => {
  app.emit({ actor: USER, name: "board.changed", data: { home } });
};

const boardHandlers = (board: FakeBoard, app: FakeApp) => ({
  "board.read": (_params: { home: string }) => {
    board.reads += 1;

    return { items: board.items.map(item => ({ ...item, geometry: { ...item.geometry } })), revision: board.revision };
  },
  "board.edit": (params: { home: string; expectedRevision: number; ops: BoardOp[] }) => {
    board.edits.push(params);

    for (const op of params.ops) applyFakeOp(board, op);

    board.revision += 1;
    emitChanged(app, params.home);

    return { revision: board.revision };
  },
  "board.presence": (body: PresenceParams) => {
    board.presence.push(body);

    return null;
  },
});

const railNodes = (): RailNode[] => withScopeRow([workstream(HOME, { name: "sketch" }), agent(AGENT_ID, "idle", "ready", { parent: HOME, name: AGENT_NAME })]);

export const installFakeExcalidraw = (): FakeExcalidraw => {
  let latest: readonly BoardElement[] = [];
  let current: BoardCanvasProps | undefined;

  const fake: FakeExcalidraw = {
    elements: () => latest,
    emitChange: elements => {
      latest = elements;
      current?.onChange(elements);
    },
    emitPointer: button => {
      current?.onPointerUpdate?.({ button });
    },
    sceneUpdates: 0,
  };

  useBoardCanvas(async () => ({
    mount: host => {
      const node = document.createElement("div");

      node.setAttribute("data-excalidraw-canvas", "true");
      host.append(node);

      return {
        render: config => {
          current = config;
          latest = config.initialData.elements;
          config.excalidrawAPI({
            updateScene: scene => {
              fake.sceneUpdates += 1;

              if (scene.elements) latest = scene.elements;
            },
          });
        },
        unmount: () => {
          node.remove();
        },
      };
    },
    convertToExcalidrawElements: skeletons => skeletons.map(skeleton => ({
      id: skeleton.id,
      type: skeleton.type,
      version: 1,
      x: skeleton.x,
      y: skeleton.y,
      width: skeleton.width,
      height: skeleton.height,
      points: skeleton.points,
      text: skeleton.text,
      strokeColor: skeleton.strokeColor,
      locked: skeleton.locked,
      customData: skeleton.customData,
    })),
  }));

  return fake;
};

export const uninstallFakeExcalidraw = () => resetBoardCanvas();

export type BoardFixture = {
  app: FakeApp;
  board: FakeBoard;
  connected: ConnectedProject;
  excalidraw: FakeExcalidraw;
  open(): void;
};

export const boardFixture = async (board: FakeBoard = fakeBoard()): Promise<BoardFixture> => {
  const excalidraw = installFakeExcalidraw();
  const app = createFakeApp();

  app.handlers["rail.tree"] = () => railNodes();
  Object.assign(app.handlers, boardHandlers(board, app));

  const connected = await connectProject(app, { name: "p", path: "/p" }, () => false, () => 0);

  await showEverything(connected);
  connected.rail.select(HOME);

  render(() => (
    <ConnectedProjectContext value={connected}>
      <BoardCentre />
    </ConnectedProjectContext>
  ));

  return {
    app,
    board,
    connected,
    excalidraw,
    open: () => {
      pullBoard({ projectPath: "/p", home: HOME, workstream: "sketch" });
    },
  };
};

export const centre = () => document.querySelector<HTMLElement>('.board-centre[data-open="true"]');

export const status = () => document.querySelector<HTMLElement>("[data-board-status]")?.textContent ?? "";

export const waitForOpen = () => waitFor(() => expect(centre()?.querySelector("[data-excalidraw-canvas]") ?? null).not.toBeNull());

export const readsOf = (app: FakeApp) => app.calls.filter(call => String(call.method) === "board.read");

export const opsOf = (fixture: BoardFixture, kind: BoardOp["op"]): BoardOp[] => fixture.board.edits.flatMap(edit => edit.ops).filter(op => op.op === kind);

export const sessionOf = (connected: ConnectedProject) => boardSession(connected, HOME);

export const pressEsc = () => {
  const inner = document.querySelector<HTMLElement>(".board-inner") ?? document.body;

  void fireEvent.keyDown(inner, { key: "Escape", bubbles: true, cancelable: true });
};
