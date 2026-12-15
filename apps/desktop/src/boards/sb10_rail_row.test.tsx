import { cleanup, fireEvent, render, waitFor } from "@solidjs/testing-library";
import { createSignal, Show } from "solid-js";
import { afterEach, expect, it, vi } from "vitest";
import { agent, workstream } from "../testing/nodes";
import { itemOf, mountRail, settled } from "../rail/railFixture";
import { ConnectedProjectContext, connectProject } from "../state/connectedProject";
import { createFakeApp } from "../testing/fakeApp";
import { BoardCentre } from "./BoardCentre";
import { boardHandlers, fakeBoard, installFakeExcalidraw, readsOf, uninstallFakeExcalidraw } from "./boardsFixture";

afterEach(() => {
  cleanup();
  uninstallFakeExcalidraw();
  vi.useRealTimers();
});

const nodes = () => [workstream("w1", { name: "one" }), agent("a1", "idle", "ready", { parent: "w1", name: "ay" }), workstream("w2", { name: "two" })];

const mountWithBoard = async () => {
  const board = fakeBoard();
  installFakeExcalidraw();
  const mounted = await mountRail(nodes(), [], () => null, () => false, {}, [], undefined, app => Object.assign(app.handlers, boardHandlers(board, app)));

  render(() => <ConnectedProjectContext value={mounted.connected}><BoardCentre /></ConnectedProjectContext>);

  return { ...mounted, board };
};

const chord = () => fireEvent.keyDown(document, { key: "s", code: "KeyS", metaKey: true });

const canvas = () => document.querySelector("[data-excalidraw-canvas]");

const boardRow = (home: string): HTMLElement => {
  const row = document.querySelector<HTMLElement>(`[data-id="board:${home}"]`);

  if (row === null) throw new Error(`no Board row for ${home}`);

  return row;
};

const homesRead = (app: Parameters<typeof readsOf>[0]) => readsOf(app).map(call => String(Object(call.params).home));

it("sb10_a_workstream_shows_a_selectable_board_row", async () => {
  const { app } = await mountWithBoard();

  expect(boardRow("w1")).not.toBeNull();
  expect(boardRow("w2")).not.toBeNull();

  fireEvent.click(boardRow("w1"));

  await waitFor(() => expect(canvas()).not.toBeNull());
  expect(boardRow("w1").hasAttribute("data-selected")).toBe(true);
  expect(homesRead(app)).toContain("w1");
});

it("sb10_selecting_another_rail_row_unmounts_the_board_and_stops_presence", async () => {
  const { app, board } = await mountWithBoard();

  for (const next of ["one", "ay", "two"]) {
    fireEvent.click(boardRow("w1"));
    await waitFor(() => expect(canvas()).not.toBeNull());

    fireEvent.click(itemOf(next));
    await waitFor(() => expect(canvas()).toBeNull());
    expect(document.querySelector(".board-centre")).toBeNull();
  }

  const beats = board.presence.length;

  await new Promise(resolve => setTimeout(resolve, 50));
  expect(board.presence.length).toBe(beats);
  expect(app.calls.length).toBeGreaterThan(0);
});

it("sb10_cmd_s_and_esc_move_the_rail_selection", async () => {
  const { rail, connected } = await mountWithBoard();

  rail.select("a1");
  await settled();
  chord();
  await waitFor(() => expect(connected.board.home()).toBe("w1"));
  await waitFor(() => expect(canvas()).not.toBeNull());
  expect(boardRow("w1").hasAttribute("data-selected")).toBe(true);

  chord();
  await waitFor(() => expect(canvas()).toBeNull());
  expect(rail.selected()).toBe("a1");

  chord();
  await waitFor(() => expect(canvas()).not.toBeNull());
  fireEvent.keyDown(document.querySelector(".board-inner") ?? document.body, { key: "Escape", bubbles: true, cancelable: true });
  await waitFor(() => expect(canvas()).toBeNull());
  expect(rail.selected()).toBe("a1");
});

it("sb10_boards_of_two_workstreams_and_two_projects_stay_apart", async () => {
  const board = fakeBoard();
  installFakeExcalidraw();

  const open = async (path: string) => {
    const app = createFakeApp();

    app.handlers["rail.tree"] = () => nodes();
    Object.assign(app.handlers, boardHandlers(board, app));

    const connected = await connectProject(app, { name: path, path }, () => false, () => 0);

    await connected.rail.settled();

    return { app, connected };
  };

  const a = await open("/a");
  const b = await open("/b");

  const [active, setActive] = createSignal(a.connected);

  render(() => <Show when={active()} keyed>{connected => <ConnectedProjectContext value={connected}><BoardCentre /></ConnectedProjectContext>}</Show>);

  a.connected.board.open("w1");
  await waitFor(() => expect(canvas()).not.toBeNull());
  a.connected.board.open("w2");
  await waitFor(() => expect(homesRead(a.app)).toEqual(expect.arrayContaining(["w1", "w2"])));

  setActive(b.connected);
  await waitFor(() => expect(canvas()).toBeNull());
  expect(b.connected.board.home()).toBeNull();
  expect(document.querySelector(".board-centre")).toBeNull();
});
