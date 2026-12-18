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
  STOPPED_NAME,
  USER_ACTOR,
  boardFixture,
  fakeBoard,
  opsOf,
  status,
  uninstallFakeExcalidraw,
  waitForOpen,
  type BoardFixture,
} from "./boardsFixture";

afterEach(async () => {
  cleanup();
  await storageIdle();
  uninstallFakeExcalidraw();
  vi.useRealTimers();
});

const rectElement = (id: string, x: number): BoardElement => ({
  id,
  type: "rectangle",
  version: 1,
  versionNonce: 1,
  x,
  y: 10,
  width: 80,
  height: 50,
});

const item = (id: string, x: number, owner = USER_ACTOR): BoardItem => ({
  id,
  owner,
  element: rectElement(id, x),
});

const openWith = async (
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

const select = (fixture: BoardFixture, ...ids: string[]) =>
  fixture.excalidraw.emitChange(fixture.excalidraw.elements(), {
    selectedElementIds: Object.fromEntries(ids.map((id) => [id, true])),
  });

const button = (name: string) =>
  [...document.querySelectorAll<HTMLButtonElement>("button")].find(
    (each) => each.textContent === name,
  );

const press = (name: string) => {
  const found = button(name);

  if (!found) throw new Error(`no button ${name}`);

  fireEvent.click(found);
};

type Sent = { id: string; text: string };

const sentOf = (fixture: BoardFixture, at: number): Sent => {
  const call = fixture.app.calls.filter(
    (each) => String(each.method) === "agent.prompt",
  )[at];

  if (!call) throw new Error("no prompt sent");

  return v.parse(v.object({ id: v.string(), text: v.string() }), call.params);
};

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

const prompts = (fixture: BoardFixture) =>
  fixture.app.calls.filter((call) => String(call.method) === "agent.prompt");

const submit = (text: string) => {
  const input = document.querySelector<HTMLInputElement>(
    `input[aria-label="${copy.composerLabel}"]`,
  );

  const form = document.querySelector("form.board-ask-form");

  if (!input || !form) throw new Error("no form");

  fireEvent.input(input, { target: { value: text } });
  fireEvent.submit(form);
};

it("sb11_ask_sends_the_svg_and_scene_json_of_the_selection_to_the_agent", async () => {
  const fixture = await openWith([item("a", 0), item("b", 200, AGENT_ACTOR)]);

  select(fixture, "a");
  await waitFor(() => expect(button(copy.polish)).toBeDefined());
  submit("what is this?");

  await waitFor(() => expect(prompts(fixture)).toHaveLength(1));

  const params = sentOf(fixture, 0);

  expect(params.id).toBe(AGENT_ID);
  expect(params.text).toContain("what is this?");
  expect(params.text).toContain(`Board home: ${HOME}`);
  expect(params.text).toContain('"id":"a"');
  expect(params.text).not.toContain('"id":"b"');
  expect(params.text).toContain("<svg");
  expect(params.text).toContain('acting: "answering"');
});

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

it("sb13_draw_with_sends_the_request_and_the_scene_to_the_agent", async () => {
  const fixture = await openWith([item("a", 0)]);

  submit("draw a cat");

  await waitFor(() => expect(prompts(fixture)).toHaveLength(1));

  const text = sentOf(fixture, 0).text;

  expect(text).toContain("draw a cat");
  expect(text).toContain(`Board home: ${HOME}`);
  expect(text).toContain("Revision: 1");
  expect(text).toContain('"id":"a"');
  expect(text).toContain("place");
});

it("sb13_an_empty_request_sends_nothing", async () => {
  const fixture = await openWith([item("a", 0)]);

  submit("   ");
  expect(prompts(fixture)).toHaveLength(0);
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

it("sb13_escape_in_the_field_clears_the_text_and_a_second_one_shuts_the_board", async () => {
  await openWith([item("a", 0)]);

  const field = () => document.querySelector<HTMLInputElement>(`input[aria-label="${copy.composerLabel}"]`);

  fireEvent.input(field() ?? document.body, { target: { value: "draw a cat" } });
  fireEvent.keyDown(field() ?? document.body, { key: "Escape" });
  expect(field()?.value).toBe("");
  expect(document.querySelector(".board-inner")).not.toBeNull();
  fireEvent.keyDown(field() ?? document.body, { key: "Escape" });
  expect(document.querySelector(".board-inner")).toBeNull();
});

it("sb13_the_agent_picker_offers_only_running_agents", async () => {
  await openWith([item("a", 0)], true, true);

  const trigger = document.querySelector<HTMLButtonElement>("form.board-ask-form .app-select-trigger");

  if (!trigger) throw new Error("no picker");

  fireEvent.click(trigger);

  await waitFor(() => expect(document.querySelectorAll(".app-combobox-item").length).toBeGreaterThan(0));

  const names = [...document.querySelectorAll(".app-combobox-item")].map((row) => row.textContent);

  expect(names).toEqual([AGENT_NAME, "bex", "cal"]);
  expect(names).not.toContain(STOPPED_NAME);
});

const rowNames = async () => {
  const trigger = document.querySelector<HTMLButtonElement>("form.board-ask-form .app-select-trigger");

  if (!trigger) throw new Error("no picker");

  fireEvent.click(trigger);
  await waitFor(() => expect(document.querySelectorAll(".app-combobox-item").length).toBeGreaterThan(0));

  return [...document.querySelectorAll(".app-combobox-item")].map((row) => row.textContent);
};

const spawns = (fixture: BoardFixture) => fixture.app.calls.filter((call) => String(call.method) === "agent.spawn");

it("sb13_the_first_row_is_new_board_agent_and_sending_from_it_starts_one", async () => {
  const fixture = await openWith([item("a", 0)], true, false, false);

  expect((await rowNames())[0]).toBe(copy.newBoardAgent);
  fireEvent.keyDown(document.activeElement ?? document.body, { key: "Escape" });
  submit("draw a cat");

  await waitFor(() => expect(spawns(fixture)).toHaveLength(1));
  expect(spawns(fixture)[0]?.params).toMatchObject({ cwd: "/p", parent: HOME, name: copy.boardAgentName });
  expect(JSON.stringify(spawns(fixture)[0]?.params)).toContain("draw a cat");
  expect(prompts(fixture)).toHaveLength(0);
  expect(JSON.stringify(spawns(fixture)[0]?.params)).not.toContain('"engine"');
});

it("sb13_a_workstream_without_agents_offers_new_board_agent", async () => {
  await openWith([item("a", 0)], false);

  expect(document.querySelector(`input[aria-label="${copy.composerLabel}"]`)).not.toBeNull();
  expect(await rowNames()).toEqual([copy.newBoardAgent]);
});

it("sb13_the_board_agent_is_the_default_and_names_the_first_row_while_it_runs", async () => {
  const fixture = await openWith([item("a", 0)], true, false, false);

  keepBoardAgent(HOME, "bex");
  submit("draw a cat");

  await waitFor(() => expect(prompts(fixture)).toHaveLength(1));
  expect(sentOf(fixture, 0).id).toBe("bex");
  expect(spawns(fixture)).toHaveLength(0);
});

it("sb13_a_started_board_agent_is_remembered_for_the_board", async () => {
  const fixture = await openWith([item("a", 0)], true, false, false);

  submit("draw a cat");
  await waitFor(() => expect(spawns(fixture)).toHaveLength(1));
  await storageIdle();
  expect(localStorage.getItem("roundup:board-agents")).toContain(`"${HOME}":"fresh"`);
});

it("sb13_typed_text_stays_in_the_field_when_the_rail_refreshes", async () => {
  const fixture = await openWith([item("a", 0)]);
  const field = () => document.querySelector<HTMLInputElement>(`input[aria-label="${copy.composerLabel}"]`);

  fireEvent.input(field() ?? document.body, { target: { value: "draw" } });
  fixture.app.emit({ actor: USER_ACTOR, name: "board.changed", data: { home: HOME } });
  await waitFor(() => expect(fixture.board.reads).toBeGreaterThan(1));
  expect(field()?.value).toBe("draw");
});

it("sb13_typing_never_makes_the_app_rewrite_the_field_behind_the_typed_text", async () => {
  await openWith([item("a", 0)]);

  const field = document.querySelector<HTMLInputElement>(`input[aria-label="${copy.composerLabel}"]`);

  if (!field) throw new Error("no field");

  const native = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value");

  if (!native?.get || !native.set) throw new Error("no native value");

  const rewrites: string[] = [];

  Object.defineProperty(field, "value", {
    configurable: true,
    get: () => native.get?.call(field),
    set: (next: string) => {
      rewrites.push(next);
      native.set?.call(field, next);
    },
  });

  for (const text of ["d", "dr", "dra"]) {
    native.set.call(field, text);
    field.dispatchEvent(new InputEvent("input", { bubbles: true, data: text.slice(-1), inputType: "insertText" }));
    await new Promise((resolve) => setTimeout(resolve, 0));
  }

  expect(field.value).toBe("dra");
  expect(rewrites).toEqual([]);
});
