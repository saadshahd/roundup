import { cleanup, waitFor } from "@solidjs/testing-library";
import { afterEach, expect, it, vi } from "vitest";
import type { BoardItem } from "@contracts/board/BoardItem";

import { copy } from "./copy";
import { elementToItem, itemToSkeleton } from "./excalidraw";
import { AGENT_ACTOR, AGENT_ID, AGENT_NAME, HOME, USER_ACTOR, boardFixture, centre, emitChanged, fakeBoard, opsOf, pressEsc, readsOf, sessionOf, status, uninstallFakeExcalidraw, waitForOpen, type BoardFixture } from "./boardsFixture";

afterEach(() => {
  cleanup();
  uninstallFakeExcalidraw();
  vi.useRealTimers();
});

const rect = (id: string, x: number, y: number, over: Partial<BoardItem> = {}): BoardItem => ({
  id,
  kind: "rect",
  owner: USER_ACTOR,
  x,
  y,
  geometry: { w: 80, h: 50 },
  text: null,
  ...over,
});

const agentRect = (id: string, x: number, y: number, over: Partial<BoardItem> = {}): BoardItem => ({
  ...rect(id, x, y),
  owner: AGENT_ACTOR,
  ...over,
});

const openWith = async (items: BoardItem[] = []): Promise<BoardFixture> => {
  const fixture = await boardFixture(fakeBoard(items));

  fixture.open();
  await waitForOpen();

  return fixture;
};

it("sb1_a_key_pull_opens_the_board_over_the_centre", async () => {
  const fixture = await openWith();

  expect(document.querySelector(".board-head .board-name")?.textContent).toBe(copy.board);
  expect(document.querySelector('.board-actor[data-actor="you"]')).not.toBeNull();
  expect(document.querySelector(`.board-actor[data-actor="${AGENT_ID}"]`)?.textContent).toContain(AGENT_NAME);
  expect(readsOf(fixture.app).at(-1)?.params).toMatchObject({ home: HOME });
});

it("sb1_the_board_persists_between_pulls", async () => {
  const fixture = await openWith();
  await waitFor(() => expect(readsOf(fixture.app).length).toBeGreaterThanOrEqual(1));

  fixture.excalidraw.emitChange([{ id: "s1", type: "freedraw", version: 1, x: 40, y: 40, points: [[0, 0], [20, 10], [40, 20]] }]);
  await waitFor(() => expect(opsOf(fixture, "add")).toHaveLength(1));

  pressEsc();
  await waitFor(() => expect(centre()).toBeNull());

  fixture.open();
  await waitForOpen();
  await waitFor(() => expect(fixture.excalidraw.elements().some(el => el.id === "s1")).toBe(true));
  expect(readsOf(fixture.app).length).toBeGreaterThanOrEqual(2);
});

it("sb2_excalidraw_changes_send_add_move_and_delete_ops", async () => {
  const fixture = await openWith();
  await waitFor(() => expect(readsOf(fixture.app).length).toBeGreaterThanOrEqual(1));

  fixture.excalidraw.emitChange([{ id: "r1", type: "rectangle", version: 1, x: 100, y: 100, width: 80, height: 50 }]);
  await waitFor(() => expect(opsOf(fixture, "add")).toHaveLength(1));

  fixture.excalidraw.emitChange([{ id: "r1", type: "rectangle", version: 2, x: 140, y: 130, width: 80, height: 50 }]);
  await waitFor(() => expect(opsOf(fixture, "move")).toHaveLength(1));
  expect(opsOf(fixture, "move")[0]).toEqual({ op: "move", id: "r1", x: 140, y: 130 });

  fixture.excalidraw.emitChange([{ id: "r1", type: "rectangle", version: 3, isDeleted: true, x: 140, y: 130, width: 80, height: 50 }]);
  await waitFor(() => expect(opsOf(fixture, "delete")).toHaveLength(1));
  expect(opsOf(fixture, "delete")[0]).toEqual({ op: "delete", id: "r1" });
});

it("sb3_locking_and_unlocking_sends_lock_ops_and_names_status", async () => {
  const fixture = await openWith([rect("mine", 100, 100)]);
  await waitFor(() => expect(fixture.excalidraw.elements()).toHaveLength(1));

  fixture.excalidraw.emitChange([{ id: "mine", type: "rectangle", version: 2, x: 100, y: 100, width: 80, height: 50, locked: true }]);
  await waitFor(() => expect(opsOf(fixture, "lock")).toHaveLength(1));
  expect(status()).toBe(copy.keptLocked(1));

  fixture.excalidraw.emitChange([{ id: "mine", type: "rectangle", version: 3, x: 100, y: 100, width: 80, height: 50, locked: false }]);
  await waitFor(() => expect(opsOf(fixture, "unlock")).toHaveLength(1));
  expect(status()).toBe(copy.releasedLock);
});

it("sb3_touching_a_foreign_locked_item_refuses_and_resyncs", async () => {
  const fixture = await openWith([agentRect("theirs", 300, 300, { locked_by: AGENT_ACTOR })]);
  await waitFor(() => expect(fixture.excalidraw.elements()).toHaveLength(1));
  expect(fixture.excalidraw.elements()[0]?.locked).toBe(true);

  const updatesBefore = fixture.excalidraw.sceneUpdates;

  fixture.excalidraw.emitChange([{ id: "theirs", type: "rectangle", version: 2, x: 360, y: 360, width: 80, height: 50, locked: true }]);

  await waitFor(() => expect(status()).toBe(copy.refusedLocked(AGENT_NAME)));
  expect(opsOf(fixture, "move")).toHaveLength(0);
  expect(fixture.excalidraw.sceneUpdates).toBeGreaterThan(updatesBefore);
  expect(fixture.excalidraw.elements()[0]?.x).toBe(300);
});

it("sb4_a_live_gesture_defers_remote_scene_updates_until_pointer_up", async () => {
  const fixture = await openWith([rect("mine", 100, 100)]);
  await waitFor(() => expect(fixture.excalidraw.elements()).toHaveLength(1));

  fixture.excalidraw.emitPointer("down");
  const updatesWhileDown = fixture.excalidraw.sceneUpdates;

  fixture.board.items = [rect("mine", 500, 500)];
  emitChanged(fixture.app);
  await waitFor(() => expect(readsOf(fixture.app).length).toBeGreaterThan(1));

  expect(fixture.excalidraw.sceneUpdates).toBe(updatesWhileDown);
  expect(fixture.excalidraw.elements()[0]?.x).toBe(100);

  fixture.excalidraw.emitPointer("up");
  expect(fixture.excalidraw.sceneUpdates).toBeGreaterThan(updatesWhileDown);
  expect(fixture.excalidraw.elements()[0]?.x).toBe(500);
});

it("sb5_the_heartbeat_runs_while_open_and_stops_when_closed", async () => {
  vi.useFakeTimers({ shouldAdvanceTime: true });
  const fixture = await openWith();
  await waitFor(() => expect(fixture.board.reads).toBeGreaterThan(0));

  const before = fixture.board.presence.length;

  await vi.advanceTimersByTimeAsync(10_000);

  expect(fixture.board.presence.length).toBeGreaterThan(before);
  expect(fixture.board.presence.at(-1)).toMatchObject({ home: HOME, holding: [], acting: null });

  fixture.excalidraw.emitPointer("down");
  expect(fixture.board.presence.at(-1)).toMatchObject({ acting: "drawing" });
  fixture.excalidraw.emitPointer("up");

  pressEsc();
  await waitFor(() => expect(centre()).toBeNull());

  const closed = fixture.board.presence.length;

  await vi.advanceTimersByTimeAsync(30_000);
  expect(fixture.board.presence.length).toBe(closed);
});

it("sb5_board_changed_refetches_and_updates_the_scene", async () => {
  const fixture = await openWith();
  await waitFor(() => expect(readsOf(fixture.app)).toHaveLength(1));

  fixture.board.items.push(agentRect("fresh", 600, 100));
  emitChanged(fixture.app);

  await waitFor(() => expect(fixture.excalidraw.elements().some(el => el.id === "fresh")).toBe(true));
  expect(sessionOf(fixture.connected).items().some(item => item.id === "fresh")).toBe(true);
});

it("sb6_board_items_round_trip_through_excalidraw_elements", () => {
  const strokeItem: BoardItem = { id: "k1", kind: "stroke", x: 10, y: 20, geometry: { points: [0, 0, 15, 25, 30, 10] }, text: null };
  const arrowItem: BoardItem = { id: "k2", kind: "arrow", x: 50, y: 60, geometry: { from: [0, 0], to: [90, -20] }, text: null };
  const textItem: BoardItem = { id: "k3", kind: "text", x: 80, y: 90, geometry: {}, text: "hello" };

  for (const original of [strokeItem, arrowItem, textItem]) {
    const skeleton = itemToSkeleton(original, "you", "#fc6a3e");
    const back = elementToItem({ ...skeleton, version: 1 });

    expect(back.kind).toBe(original.kind);
    expect(back.x).toBe(original.x);
    expect(back.y).toBe(original.y);
    expect(back.geometry).toEqual(original.geometry);
    expect(back.text).toBe(original.text);
  }
});
