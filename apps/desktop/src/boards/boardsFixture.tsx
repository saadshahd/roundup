import { fireEvent, render, waitFor } from "@solidjs/testing-library";
import { expect } from "vitest";
import type { Actor } from "@contracts/Actor";
import type { BoardItem } from "@contracts/board/BoardItem";
import type { PresentActor } from "@contracts/board/PresentActor";
import type { PresenceParams } from "@contracts/board/PresenceParams";
import type { RailNode } from "@contracts/agent/RailNode";
import { connectProject, ConnectedProjectContext, type ConnectedProject } from "../state/connectedProject";
import { useBrowserStorage } from "../state/storage";
import { createFakeApp, type FakeApp } from "../testing/fakeApp";
import { USER, workstream, agent } from "../testing/nodes";
import { showEverything, withScopeRow } from "../testing/showEverything";
import { BoardCentre } from "./BoardCentre";
import * as v from "valibot";
import { keepBoardAgent } from "./boardAgent";
import { pullBoard } from "./open";
import { boardSession } from "./session";
import { resetBoardCanvas, useBoardCanvas, type BoardCanvasProps, type CanvasGesture } from "./surface";
import type { LeftToEnd } from "./escape";
import type { BoardElement, CanvasOp } from "./excalidraw";

export const HOME = "home";

export const AGENT_ID = "agy";

export const AGENT_NAME = "agy";

export const USER_ACTOR: Actor = { kind: "user", id: "you", parent: null };

export const AGENT_ACTOR: Actor = { kind: "agent", id: AGENT_ID, parent: HOME };

export type FakeBoard = {
  items: BoardItem[];
  revision: number;
  reads: number;
  edits: { home: string; expectedRevision: number; ops: CanvasOp[] }[];
  presence: PresenceParams[];
  present: PresentActor[];
  library: unknown[];
};

export type FakeExcalidraw = {
  elements(): readonly BoardElement[];
  props(): BoardCanvasProps | undefined;
  emitChange(elements: readonly BoardElement[], appState?: CanvasGesture & LeftToEnd): void;
  emitPointer(button: "down" | "up"): void;
  state(): LeftToEnd;
  sceneUpdates: number;
  captures: (string | undefined)[];
  closedSidebars: number;
};

export const fakeBoard = (initial: BoardItem[] = []): FakeBoard => ({
  items: initial.map(item => structuredClone(item)),
  revision: 1,
  reads: 0,
  edits: [],
  presence: [],
  present: [{ actor: { kind: "agent", id: "agy", parent: "home" }, holding: [], acting: null, age_ms: 0 }],
  library: [],
});

const applyFakeOp = (board: FakeBoard, op: CanvasOp) => {
  if (op.op === "add") {
    board.items.push(structuredClone({ ...op.item, owner: op.item.owner ?? USER_ACTOR }));

    return;
  }

  if (op.op === "update") {
    for (const item of board.items) if (item.id === op.id) item.element = structuredClone(op.element);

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

    return { items: structuredClone(board.items), revision: board.revision };
  },
  "board.edit": (params: { home: string; expectedRevision: number; ops: CanvasOp[] }) => {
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
  "agent.prompt": (_params: { id: string; text: string }) => ({}),
  "agent.spawn": (params: { name?: string; parent: string | null }) => agent("fresh", "idle", "ready", { parent: params.parent, name: params.name ?? "Board Agent" }),
  "board.readPresence": () => ({ actors: structuredClone(board.present) }),
  "board.readLibrary": () => ({ libraryItems: structuredClone(board.library) }),
  "board.saveLibrary": (body: { libraryItems: unknown[] }) => {
    board.library = structuredClone(body.libraryItems);

    return null;
  },
});

export const STOPPED_NAME = "dun";

const railNodes = (withAgent = true, stopped = false): RailNode[] => withScopeRow([workstream(HOME, { name: "sketch" }), ...(withAgent ? [agent(AGENT_ID, "idle", "ready", { parent: HOME, name: AGENT_NAME }), agent("bex", "idle", "ready", { parent: HOME, name: "bex" }), agent("cal", "idle", "ready", { parent: HOME, name: "cal" })] : []), ...(stopped ? [agent("dun", "done", "terminal gone", { parent: HOME, name: STOPPED_NAME, terminal_id: null })] : [])]);

export const installFakeExcalidraw = (): FakeExcalidraw => {
  let latest: readonly BoardElement[] = [];
  let current: BoardCanvasProps | undefined;
  let state: LeftToEnd = {};

  const fake: FakeExcalidraw = {
    elements: () => latest,
    props: () => current,
    emitChange: (elements, appState) => {
      latest = elements;
      state = { ...state, ...appState };
      current?.onChange(elements, appState);
    },
    emitPointer: button => {
      current?.onPointerUpdate?.({ button });
    },
    state: () => state,
    sceneUpdates: 0,
    captures: [],
    closedSidebars: 0,
  };

  useBoardCanvas(async () => ({
    mount: host => {
      const node = document.createElement("div");

      node.setAttribute("data-excalidraw-canvas", "true");
      node.tabIndex = -1;
      host.append(node);

      return {
        render: config => {
          current = config;
          latest = config.initialData.elements;
          config.excalidrawAPI({
            refresh: () => undefined,
            updateScene: scene => {
              fake.sceneUpdates += 1;

              fake.captures.push(scene.captureUpdate);

              if (scene.elements) latest = scene.elements;

              if (scene.appState) fake.emitChange(latest, scene.appState);
            },
            getAppState: () => state,
            toggleSidebar: () => {
              fake.closedSidebars += 1;
              state = { ...state, openSidebar: null };

              return false;
            },
          });
        },
        unmount: () => {
          node.remove();
        },
      };
    },
    exportSvg: async elements => `<svg data-count="${elements.length}"></svg>`,
    restoreElements: elements => elements.map(element => ({ version: 1, x: 0, y: 0, type: "rectangle", ...structuredClone(element) })),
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

export const boardFixture = async (board: FakeBoard = fakeBoard(), withAgent = true, stopped = false): Promise<BoardFixture> => {
  const excalidraw = installFakeExcalidraw();
  const app = createFakeApp();

  localStorage.clear();
  useBrowserStorage(localStorage);

  app.handlers["rail.tree"] = () => railNodes(withAgent, stopped);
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
      pullBoard({ projectPath: "/p", home: HOME, workstream: "sketch", railItem: HOME });
    },
  };
};

export const centre = () => document.querySelector<HTMLElement>('.board-centre[data-open="true"]');

export const status = () => document.querySelector<HTMLElement>("[data-board-status]")?.textContent ?? "";

export const waitForOpen = () => waitFor(() => expect(centre()?.querySelector("[data-excalidraw-canvas]") ?? null).not.toBeNull());

export const readsOf = (app: FakeApp) => app.calls.filter(call => String(call.method) === "board.read");

export const opsOf = (fixture: BoardFixture, kind: CanvasOp["op"]): CanvasOp[] => fixture.board.edits.flatMap(edit => edit.ops).filter(op => op.op === kind);

export const sessionOf = (connected: ConnectedProject) => boardSession(connected, HOME);

export const rectElement = (id: string, x: number): BoardElement => ({
  id,
  type: "rectangle",
  version: 1,
  versionNonce: 1,
  x,
  y: 10,
  width: 80,
  height: 50,
});

export const item = (id: string, x: number, owner = USER_ACTOR): BoardItem => ({
  id,
  owner,
  element: rectElement(id, x),
});

export const openWith = async (
  items: BoardItem[],
  withAgent = true,
  stopped = false,
  own = true,
): Promise<BoardFixture> => {
  const fixture = await boardFixture(fakeBoard(items), withAgent, stopped);

  if (own) keepBoardAgent(HOME, AGENT_ID);

  fixture.open();
  await waitForOpen();
  await waitFor(() =>
    expect(fixture.excalidraw.elements()).toHaveLength(items.length),
  );

  return fixture;
};

export const select = (fixture: BoardFixture, ...ids: string[]) =>
  fixture.excalidraw.emitChange(fixture.excalidraw.elements(), {
    selectedElementIds: Object.fromEntries(ids.map((id) => [id, true])),
  });

export const button = (name: string) =>
  [...document.querySelectorAll<HTMLButtonElement>("button")].find(
    (each) => each.textContent === name || each.getAttribute("aria-label") === name,
  );

export const press = (name: string) => {
  const found = button(name);

  if (!found) throw new Error(`no button ${name}`);

  fireEvent.click(found);
};

export type Sent = { id: string; text: string };

export const sentOf = (fixture: BoardFixture, at: number): Sent => {
  const call = fixture.app.calls.filter(
    (each) => String(each.method) === "agent.prompt",
  )[at];

  if (!call) throw new Error("no prompt sent");

  return v.parse(v.object({ id: v.string(), text: v.string() }), call.params);
};

export const prompts = (fixture: BoardFixture) =>
  fixture.app.calls.filter((call) => String(call.method) === "agent.prompt");

export const spawns = (fixture: BoardFixture) => fixture.app.calls.filter((call) => String(call.method) === "agent.spawn");

export const shut = () => {
  const lip = document.querySelector<HTMLElement>(".board-lip");

  if (lip === null) throw new Error("no board lip");

  fireEvent.click(lip);
};
