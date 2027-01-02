import { cleanup, fireEvent, waitFor } from "@solidjs/testing-library";
import { readFileSync } from "node:fs";
import { afterEach, expect, it, vi } from "vitest";
import { storageIdle } from "../state/storage";
import { copy } from "./copy";
import {
  AGENT_ID,
  HOME,
  button,
  centre,
  item,
  openWith,
  press,
  rectElement,
  prompts,
  select,
  sentOf,
  shut,
  spawns,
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

const need = <T,>(found: T | null): T => {
  if (found === null) throw new Error("missing element");

  return found;
};

const pins = () => [...document.querySelectorAll<HTMLElement>(".note-pin")];

const type = async (text: string) => {
  const field = await waitFor(() => need(document.querySelector<HTMLTextAreaElement>(`textarea[aria-label="${copy.note}"]`)));

  field.value = text;
  fireEvent.keyDown(field, { key: "Enter" });
  await waitFor(() => expect(document.querySelector("textarea")).toBeNull());
};

const write = async (fixture: BoardFixture, ids: string[], text: string) => {
  select(fixture, ...ids);
  await waitFor(() => expect(button(copy.note)).toBeDefined());
  press(copy.note);
  await type(text);
};

const sendButton = () => document.querySelector<HTMLButtonElement>(`button[aria-label="${copy.sendNotes}"]`);

const dropItem = (fixture: BoardFixture, id: string) =>
  fixture.excalidraw.emitChange(
    fixture.excalidraw.elements().map(element => (element.id === id ? { ...element, isDeleted: true, version: 2 } : element)),
    { selectedElementIds: {} },
  );

const bringBackItem = (fixture: BoardFixture, id: string) =>
  fixture.excalidraw.emitChange([{ ...rectElement(id, 0), version: 3 }], { selectedElementIds: {} });

it("sb15_the_open_board_has_no_header_picker_or_send", async () => {
  await openWith([item("a", 0)]);

  expect(document.querySelector(".board-head, .board-actor")).toBeNull();
  expect(document.querySelector("input, .board-ask-form")).toBeNull();
  expect(button(copy.sendNotes)).toBeUndefined();
  expect([...(document.querySelector(".board-inner")?.children ?? [])].map(child => child.className)).toEqual(["board-body"]);
});

it("sb15_the_board_covers_the_bottom_bar_to_the_window_edge", () => {
  const css = readFileSync("src/boards/styles.css", "utf8");
  const frame = /\.board-frame\s*\{[^}]*inset:\s*([^;]+);/.exec(css)?.[1] ?? "";

  expect(frame.split(/\s+/)[2]).toBe("0");
  expect(frame).not.toContain("--rail-actions-height");
});

it("sb15_the_bottom_handle_closes_the_board", async () => {
  const fixture = await openWith([item("a", 0)]);

  shut();
  await waitFor(() => expect(centre()).toBeNull());

  void fireEvent.keyDown(document.body, { code: "KeyS", key: "s", metaKey: true });
  await waitForOpen();
  expect(fixture.excalidraw.elements()).toHaveLength(1);

  expect(document.querySelector(".board-tab")).toBeNull();
});

it("sb16_n_writes_a_note_and_a_numbered_pin_follows_the_shape", async () => {
  const fixture = await openWith([item("a", 0)]);

  select(fixture, "a");
  await waitFor(() => expect(button(copy.note)).toBeDefined());
  fireEvent.keyDown(need(document.querySelector(".board-inner")), { key: "n" });
  await type("Make this blue");

  expect(pins()[0]?.getAttribute("aria-label")).toBe(copy.pinLabel(1, "Make this blue"));
  expect(pins()[0]?.style.left).toBe("80px");
  expect(pins()[0]?.style.top).toBe("10px");

  fixture.excalidraw.emitChange(fixture.excalidraw.elements(), { selectedElementIds: {}, scrollX: 20, scrollY: 5, zoom: { value: 2 } });
  await waitFor(() => expect(pins()[0]?.style.left).toBe("200px"));
  expect(pins()[0]?.style.top).toBe("30px");
});

it("sb16_the_pill_counts_notes_and_lists_them_with_remove", async () => {
  const fixture = await openWith([item("a", 0), item("b", 100)]);

  await write(fixture, ["a"], "one");
  await write(fixture, ["b"], "two");
  expect(button(copy.noteCount(2))).toBeDefined();

  press(copy.noteCount(2));
  expect(document.querySelectorAll(".note-list li")).toHaveLength(2);

  fireEvent.click(need(document.querySelector(`button[aria-label="${copy.removeNote(1)}"]`)));
  await waitFor(() => expect(button(copy.noteCount(1))).toBeDefined());
  expect(pins()).toHaveLength(1);
});

it("sb16_a_send_gives_the_board_agent_each_note_with_its_shape", async () => {
  const fixture = await openWith([item("a", 0), item("b", 100)]);

  await write(fixture, ["a"], "one");
  await write(fixture, ["b"], "two");
  fireEvent.click(need(sendButton()));
  await waitFor(() => expect(prompts(fixture)).toHaveLength(1));

  const sent = sentOf(fixture, 0);

  expect(sent.id).toBe(AGENT_ID);
  expect(sent.text).toContain("one");
  expect(sent.text).toContain("two");
  expect(sent.text).toContain('"id":"a"');
  expect(sent.text).toContain('"id":"b"');
  await waitFor(() => expect(pins()).toHaveLength(0));
});

it("sb16_a_note_on_its_way_is_never_sent_twice", async () => {
  const fixture = await openWith([item("a", 0)]);
  let release: () => void = () => {};

  fixture.app.handlers["agent.prompt"] = () =>
    new Promise<{}>(resolve => {
      release = () => resolve({});
    });
  await write(fixture, ["a"], "one");
  fireEvent.click(need(sendButton()));
  await waitFor(() => expect(prompts(fixture)).toHaveLength(1));

  expect(pins()[0]?.hasAttribute("disabled")).toBe(true);
  fireEvent.click(need(sendButton()));
  expect(prompts(fixture)).toHaveLength(1);
  release();
  await waitFor(() => expect(pins()).toHaveLength(0));
});

it("sb16_a_send_with_no_board_agent_starts_one_with_the_notes_as_its_first_prompt", async () => {
  const fixture = await openWith([item("a", 0)], true, false, false);

  await write(fixture, ["a"], "one");
  fireEvent.click(need(sendButton()));
  await waitFor(() => expect(pins()).toHaveLength(0));

  expect(spawns(fixture)).toHaveLength(1);
  expect(spawns(fixture)[0]?.params).toMatchObject({ name: copy.boardAgentName, parent: HOME, prompt: expect.stringContaining("one") });
  expect(prompts(fixture)).toHaveLength(0);
});

it("sb16_notes_over_the_first_prompt_limit_are_prompted_after_the_start", async () => {
  const fixture = await openWith([item("a", 0)], true, false, false);

  await write(fixture, ["a"], "é".repeat(4100));
  fireEvent.click(need(sendButton()));
  await waitFor(() => expect(pins()).toHaveLength(0));

  expect(spawns(fixture)).toHaveLength(1);
  expect(spawns(fixture)[0]?.params).toMatchObject({ prompt: null });
  expect(prompts(fixture)).toHaveLength(1);
});

it("sb16_a_started_board_agent_is_remembered_for_the_board", async () => {
  const fixture = await openWith([item("a", 0)], true, false, false);

  await write(fixture, ["a"], "one");
  fireEvent.click(need(sendButton()));
  await waitFor(() => expect(spawns(fixture)).toHaveLength(1));
  await storageIdle();
  expect(localStorage.getItem("roundup:board-agents")).toContain(`"${HOME}":"fresh"`);
});

it("sb16_a_failed_send_or_no_reply_keeps_the_notes_and_offers_retry", async () => {
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });

  const fixture = await openWith([item("a", 0)]);

  fixture.app.handlers["agent.prompt"] = () => new Promise<{}>(() => {});
  await write(fixture, ["a"], "one");
  fireEvent.click(need(sendButton()));
  await vi.advanceTimersByTimeAsync(120_000);

  expect(document.querySelector("[data-board-status]")?.textContent).toBe(copy.notesNoReply);
  expect(pins()).toHaveLength(1);
  expect(document.querySelector(`button[aria-label="${copy.retry}"]`)).not.toBeNull();
});

it("sb16_closing_the_board_keeps_a_half_written_note", async () => {
  const fixture = await openWith([item("a", 0)]);

  await write(fixture, ["a"], "one");
  shut();
  await waitFor(() => expect(centre()).toBeNull());
  fixture.open();
  await waitForOpen();
  await waitFor(() => expect(fixture.excalidraw.elements()).toHaveLength(1));
  fixture.excalidraw.emitChange(fixture.excalidraw.elements(), { selectedElementIds: {} });

  await waitFor(() => expect(pins()).toHaveLength(1));
});

it("sb16_a_deleted_shapes_note_leaves_pin_count_and_send", async () => {
  const fixture = await openWith([item("a", 0)]);

  await write(fixture, ["a"], "one");
  dropItem(fixture, "a");

  await waitFor(() => expect(pins()).toHaveLength(0));
  expect(button(copy.noteCount(1))).toBeUndefined();
  expect(sendButton()).toBeNull();
});

it("sb16_undoing_a_delete_brings_the_note_back", async () => {
  const fixture = await openWith([item("a", 0)]);

  await write(fixture, ["a"], "one");
  dropItem(fixture, "a");
  await waitFor(() => expect(pins()).toHaveLength(0));
  bringBackItem(fixture, "a");

  await waitFor(() => expect(pins()).toHaveLength(1));
  expect(button(copy.noteCount(1))).toBeDefined();
});

it("sb16_a_note_on_its_way_still_arrives_when_its_shape_is_deleted", async () => {
  const fixture = await openWith([item("a", 0)]);
  let release: () => void = () => {};

  fixture.app.handlers["agent.prompt"] = () =>
    new Promise<{}>(resolve => {
      release = () => resolve({});
    });
  await write(fixture, ["a"], "one");
  fireEvent.click(need(sendButton()));
  await waitFor(() => expect(prompts(fixture)).toHaveLength(1));
  dropItem(fixture, "a");
  release();

  await waitFor(() => expect(document.querySelector("[data-board-status]")?.textContent).toBe(copy.sentNotes(1)));
  expect(sentOf(fixture, 0).text).toContain("one");
});

it("sb16_polish_sits_beside_note_and_its_state_shows_in_the_pill", async () => {
  const fixture = await openWith([item("a", 0)]);

  select(fixture, "a");
  await waitFor(() => expect(button(copy.polish)).toBeDefined());
  expect(button(copy.note)?.parentElement).toBe(button(copy.polish)?.parentElement);

  press(copy.polish);
  await waitFor(() => expect(document.querySelector("[data-board-status]")?.textContent).toBe(copy.polishing));
  expect(button(copy.polish)?.getAttribute("aria-busy")).toBe("true");
});

const slowSend = async () => {
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });

  const fixture = await openWith([item("a", 0), item("b", 1)]);
  const slow: { release: (ok: boolean) => void }[] = [];

  fixture.app.handlers["agent.prompt"] = () =>
    new Promise<{}>((resolve, reject) => {
      slow.push({ release: ok => (ok ? resolve({}) : reject(new Error("no"))) });
    });
  await write(fixture, ["a"], "one");
  fireEvent.click(need(sendButton()));
  await vi.advanceTimersByTimeAsync(120_000);

  return { fixture, slow };
};

const retryButton = () => document.querySelector<HTMLButtonElement>(`button[aria-label="${copy.retry}"]`);

it("sb17_retry_after_no_reply_sends_nothing_while_the_first_send_is_pending", async () => {
  const { fixture } = await slowSend();

  fireEvent.click(need(retryButton()));
  await vi.advanceTimersByTimeAsync(10);

  expect(prompts(fixture)).toHaveLength(1);
  expect(pins()).toHaveLength(1);
  expect(document.querySelector("[data-board-status]")?.textContent).toBe(copy.firstSendWaiting);
});

it("sb17_a_late_reply_delivers_the_notes_once", async () => {
  const { fixture, slow } = await slowSend();

  slow[0]?.release(true);
  await vi.advanceTimersByTimeAsync(10);

  expect(pins()).toHaveLength(0);
  expect(retryButton()).toBeNull();
  expect(prompts(fixture)).toHaveLength(1);
});

it("sb17_a_late_failure_then_retry_sends_the_notes_once", async () => {
  const { fixture, slow } = await slowSend();

  slow[0]?.release(false);
  await vi.advanceTimersByTimeAsync(10);
  expect(pins()).toHaveLength(1);
  fireEvent.click(need(retryButton()));
  await vi.advanceTimersByTimeAsync(10);

  expect(prompts(fixture)).toHaveLength(2);
});

it("sb17_a_note_written_while_a_send_is_held_goes_in_the_next_send", async () => {
  const { fixture, slow } = await slowSend();

  await write(fixture, ["b"], "two");
  slow[0]?.release(true);
  await vi.advanceTimersByTimeAsync(10);
  fireEvent.click(need(sendButton()));
  await vi.advanceTimersByTimeAsync(10);

  expect(prompts(fixture)).toHaveLength(2);
  expect(JSON.stringify(prompts(fixture)[1])).toContain("two");
  expect(JSON.stringify(prompts(fixture)[1])).not.toContain("one");
});
