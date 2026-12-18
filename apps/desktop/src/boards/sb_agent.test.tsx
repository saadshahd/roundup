import { cleanup, fireEvent, waitFor } from "@solidjs/testing-library";
import * as v from "valibot";
import { afterEach, expect, it, vi } from "vitest";
import type { BoardItem } from "@contracts/board/BoardItem";
import { storageIdle } from "../state/storage";
import { keepBoardAgent } from "./boardAgent";
import { copy } from "./copy";
import type { BoardElement } from "./excalidraw";
import {
  AGENT_ACTOR,
  AGENT_ID,
  AGENT_NAME,
  HOME,
  USER_ACTOR,
  opsOf,
  status,
  button,
  type BoardFixture,
  item,
  openWith,
  press,
  prompts,
  select,
  sentOf,
  uninstallFakeExcalidraw,
} from "./boardsFixture";

afterEach(async () => {
  cleanup();
  await storageIdle();
  uninstallFakeExcalidraw();
  vi.useRealTimers();
});

const seenIds = (map: Map<string, unknown>, actor: string): string => {
  const parsed = v.parse(
    v.map(
      v.string(),
      v.object({ selectedElementIds: v.record(v.string(), v.boolean()) }),
    ),
    map,
  );

  return Object.keys(parsed.get(actor)?.selectedElementIds ?? {}).join();
};

it("sb11_the_answers_element_ids_are_highlighted_on_the_canvas", async () => {
  const fixture = await openWith([item("a", 0)]);
  const seen = vi.fn();

  fixture.excalidraw
    .props()
    ?.excalidrawAPI({ updateScene: (scene) => seen(scene.collaborators) });
  fixture.board.present = [
    {
      actor: AGENT_ACTOR,
      holding: ["a", "ghost"],
      acting: "answering",
      age_ms: 10,
    },
  ];
  fixture.app.emit({
    actor: USER_ACTOR,
    name: "board.changed",
    data: { home: HOME },
  });

  await waitFor(() => {
    expect(
      seen.mock.calls.some(
        (call) => call[0] !== undefined && seenIds(call[0], AGENT_ID) === "a",
      ),
    ).toBe(true);
  });

  fixture.board.present = [];
  fixture.app.emit({
    actor: USER_ACTOR,
    name: "board.changed",
    data: { home: HOME },
  });
  await waitFor(() => expect(seen.mock.calls.at(-1)?.[0]?.size).toBe(0));
});

const polishStart = async () => {
  const fixture = await openWith([item("r1", 0), item("r2", 100)]);

  select(fixture, "r1", "r2");
  await waitFor(() => expect(button(copy.polish)).toBeDefined());
  press(copy.polish);
  await waitFor(() => expect(prompts(fixture)).toHaveLength(1));

  return fixture;
};

const agentPolishes = (fixture: BoardFixture) => {
  fixture.board.items = [item("c1", 0, AGENT_ACTOR)];
  fixture.board.revision += 1;
  fixture.app.emit({
    actor: USER_ACTOR,
    name: "board.changed",
    data: { home: HOME },
  });
};

it("sb12_polish_sends_the_selection_and_marks_it_held", async () => {
  const fixture = await polishStart();

  expect(sentOf(fixture, 0).text).toContain("board.edit");
  expect(sentOf(fixture, 0).text).toContain('acting: "polishing"');
  expect(fixture.board.presence.at(-1)).toMatchObject({
    home: HOME,
    holding: ["r1", "r2"],
    acting: "polishing",
  });
});

it("sb12_the_clean_version_replaces_the_rough_one_in_one_revision", async () => {
  const fixture = await polishStart();

  agentPolishes(fixture);
  await waitFor(() =>
    expect(fixture.board.presence.at(-1)).toMatchObject({
      holding: [],
      acting: null,
    }),
  );
  expect(button(copy.undo)).toBeDefined();
});

it("sb12_undo_restores_the_rough_version_in_one_step", async () => {
  const fixture = await polishStart();

  agentPolishes(fixture);
  await waitFor(() => expect(button(copy.undo)).toBeDefined());
  press(copy.undo);

  await waitFor(() => expect(fixture.board.edits).toHaveLength(1));
  expect(
    fixture.board.edits.flatMap((edit) => edit.ops).map((op) => op.op),
  ).toEqual(["delete", "add", "add"]);
  expect(opsOf(fixture, "delete")).toEqual([{ op: "delete", id: "c1" }]);
  expect(button(copy.undo)).toBeUndefined();
});

it("sb12_a_refused_or_unanswered_polish_leaves_the_selection", async () => {
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });

  const fixture = await polishStart();

  await vi.advanceTimersByTimeAsync(120_000);
  expect(status()).toBe(copy.noReply(AGENT_NAME));
  expect(fixture.board.items.map((each) => each.id)).toEqual(["r1", "r2"]);
  expect(fixture.board.edits).toHaveLength(0);
});

it("sb12_a_refused_polish_names_the_refusal_and_keeps_the_selection", async () => {
  const fixture = await polishStart();

  const changed = () =>
    fixture.app.emit({
      actor: USER_ACTOR,
      name: "board.changed",
      data: { home: HOME },
    });

  fixture.board.present = [
    {
      actor: AGENT_ACTOR,
      holding: ["r1", "r2"],
      acting: "polishing",
      age_ms: 10,
    },
  ];
  changed();
  await waitFor(() => expect(fixture.board.presence.length).toBeGreaterThan(0));
  fixture.board.present = [];
  changed();

  await waitFor(() => expect(status()).toBe(copy.polishRefused(AGENT_NAME)));
  expect(fixture.board.items.map((each) => each.id)).toEqual(["r1", "r2"]);
  expect(fixture.board.edits).toHaveLength(0);
});

it("sb12_presence_cleared_before_the_board_read_still_offers_undo", async () => {
  const fixture = await polishStart();

  const changed = () =>
    fixture.app.emit({
      actor: USER_ACTOR,
      name: "board.changed",
      data: { home: HOME },
    });

  fixture.board.present = [
    {
      actor: AGENT_ACTOR,
      holding: ["r1", "r2"],
      acting: "polishing",
      age_ms: 10,
    },
  ];
  changed();
  await waitFor(() => expect(fixture.board.presence.length).toBeGreaterThan(0));

  const read = fixture.app.handlers["board.read"];

  if (!read) throw new Error("no board.read handler");

  let answer: () => void = () => {};

  const pending = new Promise<void>((resolve) => {
    answer = resolve;
  });

  fixture.app.handlers["board.read"] = async (params) => {
    await pending;

    return read(params);
  };

  fixture.board.items = [item("c1", 0, AGENT_ACTOR)];
  fixture.board.revision += 1;
  fixture.board.present = [];
  changed();
  await waitFor(() =>
    expect(
      fixture.app.calls.filter(
        (call) => String(call.method) === "board.readPresence",
      ).length,
    ).toBeGreaterThan(2),
  );
  answer();

  await waitFor(() => expect(button(copy.undo)).toBeDefined());
  expect(status()).not.toBe(copy.polishRefused(AGENT_NAME));
});

it("sb13_what_the_agent_draws_appears_owned_by_it", async () => {
  const fixture = await openWith([item("a", 0)]);

  fixture.board.items.push(item("n", 300, AGENT_ACTOR));
  fixture.app.emit({
    actor: USER_ACTOR,
    name: "board.changed",
    data: { home: HOME },
  });
  await waitFor(() =>
    expect(
      fixture.excalidraw.elements().some((element) => element.id === "n"),
    ).toBe(true),
  );
  expect(
    fixture.excalidraw.elements().find((element) => element.id === "n")
      ?.strokeColor,
  ).not.toBe(
    fixture.excalidraw.elements().find((element) => element.id === "a")
      ?.strokeColor,
  );
});
