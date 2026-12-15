import { cleanup, fireEvent, screen, waitFor } from "@solidjs/testing-library";
import { afterEach, expect, it, vi } from "vitest";
import type { BoardItem } from "@contracts/board/BoardItem";

import { copy } from "./copy";
import type { BoardElement } from "./excalidraw";
import { AGENT_ACTOR, AGENT_ID, AGENT_NAME, HOME, USER_ACTOR, boardFixture, centre, emitChanged, fakeBoard, opsOf, pressEsc, readsOf, sessionOf, status, uninstallFakeExcalidraw, waitForOpen, type BoardFixture } from "./boardsFixture";

afterEach(() => {
  cleanup();
  uninstallFakeExcalidraw();
  vi.useRealTimers();
});

const rectElement = (id: string, x: number, y: number, over: Partial<BoardElement> = {}): BoardElement => ({
  id,
  type: "rectangle",
  version: 1,
  versionNonce: 11,
  x,
  y,
  width: 80,
  height: 50,
  strokeColor: "#1e1e1e",
  ...over,
});

const rect = (id: string, x: number, y: number, over: Partial<BoardItem> = {}): BoardItem => ({
  id,
  owner: USER_ACTOR,
  element: rectElement(id, x, y),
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

it("sb2_excalidraw_changes_send_add_update_and_delete_ops", async () => {
  const fixture = await openWith();
  await waitFor(() => expect(readsOf(fixture.app).length).toBeGreaterThanOrEqual(1));

  fixture.excalidraw.emitChange([rectElement("r1", 100, 100)]);
  await waitFor(() => expect(opsOf(fixture, "add")).toHaveLength(1));

  fixture.excalidraw.emitChange([rectElement("r1", 140, 130, { version: 2 })]);
  await waitFor(() => expect(opsOf(fixture, "update")).toHaveLength(1));
  expect(opsOf(fixture, "update")[0]).toEqual({ op: "update", id: "r1", element: rectElement("r1", 140, 130, { version: 2 }) });

  fixture.excalidraw.emitChange([rectElement("r1", 140, 130, { version: 3, isDeleted: true })]);
  await waitFor(() => expect(opsOf(fixture, "delete")).toHaveLength(1));
  expect(opsOf(fixture, "delete")[0]).toEqual({ op: "delete", id: "r1" });
});

it("sb3_locking_and_unlocking_sends_lock_ops_and_names_status", async () => {
  const fixture = await openWith([rect("mine", 100, 100)]);
  await waitFor(() => expect(fixture.excalidraw.elements()).toHaveLength(1));

  fixture.excalidraw.emitChange([rectElement("mine", 100, 100, { version: 2, locked: true })]);
  await waitFor(() => expect(opsOf(fixture, "lock")).toHaveLength(1));
  expect(status()).toBe(copy.keptLocked(1));

  fixture.excalidraw.emitChange([rectElement("mine", 100, 100, { version: 3, locked: false })]);
  await waitFor(() => expect(opsOf(fixture, "unlock")).toHaveLength(1));
  expect(status()).toBe(copy.releasedLock);
});

it("sb3_touching_a_foreign_locked_item_refuses_and_resyncs", async () => {
  const fixture = await openWith([agentRect("theirs", 300, 300, { locked_by: AGENT_ACTOR })]);
  await waitFor(() => expect(fixture.excalidraw.elements()).toHaveLength(1));
  expect(fixture.excalidraw.elements()[0]?.locked).toBe(true);

  const updatesBefore = fixture.excalidraw.sceneUpdates;

  fixture.excalidraw.emitChange([rectElement("theirs", 360, 360, { version: 2, locked: true })]);

  await waitFor(() => expect(status()).toBe(copy.refusedLocked(AGENT_NAME)));
  expect(fixture.board.edits).toHaveLength(0);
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

const stroke = (points: number, version: number): BoardElement => ({
  id: "pen",
  type: "freedraw",
  version,
  versionNonce: version * 7,
  x: 20,
  y: 30,
  width: points * 3,
  height: points * 2,
  strokeColor: "#e03131",
  strokeWidth: 2,
  points: Array.from({ length: points }, (_, at) => [at * 3, at * 2]),
  pressures: [],
  simulatePressure: true,
});

const drawn = (fixture: BoardFixture, id: string) => fixture.board.items.find(item => item.id === id)?.element;

const reopened = async (fixture: BoardFixture) => {
  pressEsc();
  await waitFor(() => expect(centre()).toBeNull());
  fixture.open();
  await waitForOpen();
};

it("sb8_a_pen_stroke_keeps_every_point", async () => {
  const fixture = await openWith();
  await waitFor(() => expect(readsOf(fixture.app)).toHaveLength(1));

  fixture.excalidraw.emitPointer("down");
  fixture.excalidraw.emitChange([stroke(1, 1)], { newElement: { id: "pen" } });
  fixture.excalidraw.emitChange([stroke(24, 24)], { newElement: { id: "pen" } });
  fixture.excalidraw.emitPointer("up");

  expect(fixture.board.edits).toHaveLength(0);

  fixture.excalidraw.emitChange([stroke(25, 25)], {});
  await waitFor(() => expect(fixture.board.edits).toHaveLength(1));
  expect(fixture.board.edits[0]?.ops).toEqual([{ op: "add", item: { id: "pen", element: stroke(25, 25) } }]);

  await reopened(fixture);
  await waitFor(() => expect(fixture.excalidraw.elements().find(el => el.id === "pen")).toMatchObject(stroke(25, 25)));
});

it("sb8_a_dragged_rect_keeps_its_size", async () => {
  const fixture = await openWith();
  await waitFor(() => expect(readsOf(fixture.app)).toHaveLength(1));

  fixture.excalidraw.emitPointer("down");
  fixture.excalidraw.emitChange([rectElement("box", 50, 60, { width: 1, height: 1 })], { newElement: { id: "box" } });
  fixture.excalidraw.emitChange([rectElement("box", 50, 60, { version: 9, width: 240, height: 130 })], { newElement: { id: "box" } });
  fixture.excalidraw.emitPointer("up");
  fixture.excalidraw.emitChange([rectElement("box", 50, 60, { version: 10, width: 240, height: 130 })], {});

  await waitFor(() => expect(opsOf(fixture, "add")).toHaveLength(1));
  expect(drawn(fixture, "box")).toMatchObject({ width: 240, height: 130 });

  await reopened(fixture);
  await waitFor(() => expect(fixture.excalidraw.elements().find(el => el.id === "box")).toMatchObject({ width: 240, height: 130 }));
});

it("sb8_a_resize_after_add_persists", async () => {
  const fixture = await openWith([rect("box", 50, 60)]);
  await waitFor(() => expect(fixture.excalidraw.elements()).toHaveLength(1));

  fixture.excalidraw.emitPointer("down");
  fixture.excalidraw.emitChange([rectElement("box", 50, 60, { version: 2, width: 300, height: 90 })], { isResizing: true });
  fixture.excalidraw.emitPointer("up");
  fixture.excalidraw.emitChange([rectElement("box", 50, 60, { version: 3, width: 300, height: 90, strokeColor: "#2f9e44" })], {});

  await waitFor(() => expect(opsOf(fixture, "update")).toHaveLength(1));
  expect(drawn(fixture, "box")).toEqual(rectElement("box", 50, 60, { version: 3, width: 300, height: 90, strokeColor: "#2f9e44" }));
});

const TOOL_ELEMENTS = {
  rectangle: rectElement("t-rect", 0, 0, { fillStyle: "hachure", backgroundColor: "#ffc9c9", strokeStyle: "dashed", roundness: { type: 3 } }),
  diamond: { id: "t-diamond", type: "diamond", version: 3, x: 10, y: 10, width: 120, height: 70, strokeColor: "#1971c2", backgroundColor: "transparent" },
  ellipse: { id: "t-ellipse", type: "ellipse", version: 4, x: 20, y: 20, width: 140, height: 60, strokeColor: "#2f9e44", strokeWidth: 4 },
  arrow: { id: "t-arrow", type: "arrow", version: 5, x: 30, y: 30, width: 90, height: 40, points: [[0, 0], [40, 30], [90, 40]], strokeColor: "#9c36b5", startArrowhead: null, endArrowhead: "triangle" },
  line: { id: "t-line", type: "line", version: 6, x: 40, y: 40, width: 80, height: 20, points: [[0, 0], [80, 20]], strokeColor: "#f08c00", strokeStyle: "dotted" },
  freedraw: stroke(12, 12),
  text: { id: "t-text", type: "text", version: 7, x: 50, y: 50, width: 60, height: 25, strokeColor: "#1e1e1e", text: "hello", originalText: "hello", fontSize: 28, fontFamily: 5, textAlign: "center" },
  image: { id: "t-image", type: "image", version: 8, x: 60, y: 60, width: 100, height: 100, strokeColor: "transparent", fileId: "f1", status: "saved", scale: [1, 1] },
  frame: { id: "t-frame", type: "frame", version: 9, x: 70, y: 70, width: 400, height: 300, strokeColor: "#bbb", name: "Plan" },
  embeddable: { id: "t-embed", type: "embeddable", version: 10, x: 80, y: 80, width: 320, height: 180, strokeColor: "#1e1e1e", link: "https://example.com" },
} satisfies Record<string, BoardElement>;

it("sb8_each_toolbar_tool_round_trips_through_the_daemon", async () => {
  const fixture = await openWith();
  await waitFor(() => expect(readsOf(fixture.app)).toHaveLength(1));

  const tools: Record<string, boolean> = fixture.excalidraw.props()?.UIOptions.tools ?? {};
  const shown = Object.entries(TOOL_ELEMENTS).filter(([tool]) => tools[tool] !== false);

  expect(shown.map(([tool]) => tool)).not.toContain("image");

  for (const [, element] of shown) {
    fixture.excalidraw.emitPointer("down");
    fixture.excalidraw.emitChange([...fixture.excalidraw.elements(), element], { newElement: { id: element.id } });
    fixture.excalidraw.emitPointer("up");
    fixture.excalidraw.emitChange(fixture.excalidraw.elements(), {});
  }

  await waitFor(() => expect(opsOf(fixture, "add")).toHaveLength(shown.length));
  await reopened(fixture);

  for (const [tool, element] of shown) {
    await waitFor(() => expect(fixture.excalidraw.elements().find(el => el.id === element.id), tool).toEqual({ ...element, locked: false }));
  }
});

it("sb8_a_resync_mid_gesture_keeps_the_gesture", async () => {
  const fixture = await openWith();
  await waitFor(() => expect(readsOf(fixture.app)).toHaveLength(1));

  fixture.excalidraw.emitPointer("down");
  fixture.excalidraw.emitChange([stroke(1, 1)], { newElement: { id: "pen" } });

  fixture.board.items.push({ id: "theirs", owner: AGENT_ACTOR, element: rectElement("theirs", 400, 400) });
  emitChanged(fixture.app);
  await waitFor(() => expect(readsOf(fixture.app)).toHaveLength(2));

  fixture.excalidraw.emitChange([stroke(30, 30)], { newElement: { id: "pen" } });
  fixture.excalidraw.emitPointer("up");
  expect(fixture.excalidraw.elements().find(el => el.id === "pen")).toMatchObject({ points: stroke(30, 30).points });

  fixture.excalidraw.emitChange([stroke(31, 31)], {});

  await waitFor(() => expect(fixture.excalidraw.elements().map(el => el.id).sort()).toEqual(["pen", "theirs"]));
  expect(fixture.excalidraw.elements().find(el => el.id === "pen")).toMatchObject({ points: stroke(31, 31).points });
  expect(opsOf(fixture, "delete")).toHaveLength(0);
  expect(drawn(fixture, "theirs")).toEqual(rectElement("theirs", 400, 400));
});

it("sb9_a_library_item_survives_close_and_daemon_restart", async () => {
  const fixture = await openWith();
  const item = { id: "mine", status: "unpublished", created: 1, name: "Mine", elements: [rectElement("m1", 0, 0)] };

  await fixture.excalidraw.props()?.library.save({ libraryItems: [item] });
  expect(fixture.app.calls.filter(call => String(call.method) === "board.saveLibrary")).toHaveLength(1);

  pressEsc();
  await waitFor(() => expect(centre()).toBeNull());
  fixture.open();
  await waitForOpen();

  expect(await fixture.excalidraw.props()?.library.load()).toEqual({ libraryItems: [item] });
});

const absent = () => document.querySelector("[data-board-absent] .board-actor-name");

it("sb7_a_present_agent_is_named", async () => {
  const board = fakeBoard();
  board.present = [
    { actor: { kind: "agent", id: AGENT_ID, parent: HOME }, holding: [], acting: null, age_ms: 29_000 },
    { actor: { kind: "agent", id: "bex", parent: HOME }, holding: [], acting: "drawing", age_ms: 45_000 },
  ];
  await boardFixture(board).then(fixture => fixture.open());
  await waitForOpen();

  await waitFor(() => expect(document.querySelector('.board-actor[data-actor="bex"]')).not.toBeNull());
  expect(document.querySelector(`.board-actor[data-actor="${AGENT_ID}"]`)?.textContent).toContain(AGENT_NAME);
  expect(document.querySelector('.board-actor[data-actor="you"]')).not.toBeNull();
  expect(document.querySelector('.board-actor[data-actor="cal"]')).toBeNull();
});

it("sb7_absent_agents_collapse_into_one_count", async () => {
  const board = fakeBoard();
  board.present = [{ actor: { kind: "agent", id: AGENT_ID, parent: HOME }, holding: [], acting: null, age_ms: 31_000 }];
  const fixture = await boardFixture(board);

  fixture.open();
  await waitForOpen();

  await waitFor(() => expect(absent()?.textContent).toBe(copy.absent(3)));
  expect(document.querySelector(`.board-actor[data-actor="${AGENT_ID}"]`)).toBeNull();

  board.present = [
    { actor: { kind: "agent", id: AGENT_ID, parent: HOME }, holding: [], acting: null, age_ms: 0 },
    { actor: { kind: "agent", id: "bex", parent: HOME }, holding: [], acting: null, age_ms: 0 },
  ];
  emitChanged(fixture.app);

  await waitFor(() => expect(absent()?.textContent).toBe(copy.absent(1)));
  expect(document.querySelector('.board-actor[data-actor="bex"]')).not.toBeNull();
});

it("sb7_the_count_lists_names_on_hover", async () => {
  const board = fakeBoard();
  board.present = [];
  await boardFixture(board).then(fixture => fixture.open());
  await waitForOpen();

  await waitFor(() => expect(absent()?.textContent).toBe(copy.absent(3)));
  const count = absent();

  if (!count) throw new Error("no count");

  fireEvent.pointerEnter(count, { pointerType: "mouse", clientX: 0, clientY: 0 });
  const listed = (await screen.findByRole("tooltip")).textContent ?? "";

  for (const name of [AGENT_NAME, "bex", "cal"]) expect(listed).toContain(name);
});
