import { cleanup, fireEvent, screen } from "@solidjs/testing-library";
import { createRoot } from "solid-js";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { BUSY_MS, createBusy } from "../state/busy";
import { agent, USER } from "../testing/nodes";
import { TOAST_AGENT as AGENT, by, mountToasts, status, toastTodo as todo } from "./toastFixture";

const IDS = ["a", "b", "c", "d"];

const tree = () => ["scout", "mason", "wren", "pike"].map((name, index) => agent(IDS[index] ?? "z", "working", "x", { name }));

const settle = async () => {
  await vi.advanceTimersByTimeAsync(0);
  await vi.advanceTimersToNextFrame();
};

const first = (cards: HTMLElement[]): HTMLElement => {
  const [card] = cards;

  if (!card) throw new Error("no card showing");

  return card;
};

const names = (cards: HTMLElement[]) => cards.map((card) => card.textContent?.trim());

/** A busy flag the test turns off, as the user stopping would. */
const busyFlag = () => {
  let busy = true;

  return { busy: () => busy, stop: () => { busy = false; } };
};

beforeEach(() => vi.useFakeTimers());

afterEach(() => {
  cleanup();
  document.body.replaceChildren();
  vi.useRealTimers();
});

describe("u9681a while the user is busy in the centre, one Toast shows", () => {
  it("u9681a_ten_events_while_typing_show_one_card_at_a_time_most_important_first", async () => {
    const flag = busyFlag();
    const { app, toasts } = await mountToasts(tree(), { busy: flag.busy, todos: [todo(7, USER, "ship it")] });

    app.emit(by(AGENT, { name: "todo.updated", data: todo(7, USER, "ship it") }));
    await settle();
    app.emit(status("b", "error"));
    app.emit(status("c", "needs-you"));
    app.emit(status("d", "error"));
    await settle();

    // The first event found the centre free of cards, so it shows; the rest wait with no stack and no summary.
    expect(toasts()).toHaveLength(1);

    const seen: (string | undefined)[] = [];

    for (let step = 0; step < 4; step++) {
      await vi.advanceTimersByTimeAsync(5000);
      await settle();
      expect(toasts().length).toBeLessThanOrEqual(1);
      seen.push(names(toasts())[0]);
    }

    expect(seen).toEqual(["wren Needs you", "mason", "pike", undefined]);
  });

  it("u9681a_equal_importance_shows_the_oldest_first", async () => {
    const { app, toasts } = await mountToasts(tree(), { busy: busyFlag().busy });

    app.emit(status("a", "needs-you"));
    app.emit(status("c", "needs-you"));
    app.emit(status("b", "needs-you"));
    await settle();
    expect(names(toasts())).toEqual(["scout Needs you"]);
    await vi.advanceTimersByTimeAsync(5000);
    await settle();
    expect(names(toasts())).toEqual(["wren Needs you"]);
    await vi.advanceTimersByTimeAsync(5000);
    await settle();
    expect(names(toasts())).toEqual(["mason Needs you"]);
  });

  it("u9681a_busy_plays_no_sound", async () => {
    const { app, sounds } = await mountToasts(tree(), { busy: busyFlag().busy });

    app.emit(status("a", "needs-you"));
    app.emit(status("b", "error"));
    await settle();
    await vi.advanceTimersByTimeAsync(5000);
    await settle();
    expect(sounds).toHaveLength(0);
  });

  it("u9681a_a_leaving_card_shows_the_next_held_one", async () => {
    const { app, toasts } = await mountToasts(tree(), { busy: busyFlag().busy });

    app.emit(status("a", "error"));
    app.emit(status("b", "needs-you"));
    await settle();
    expect(names(toasts())).toEqual(["scout"]);
    fireEvent.click(first(toasts()));
    await settle();
    expect(names(toasts())).toEqual(["mason Needs you"]);
  });

  it("u9681a_a_failure_toast_never_blocks_past_the_busy_time", async () => {
    const flag = busyFlag();
    const { app, toasts } = await mountToasts(tree(), { busy: flag.busy, unreadable: true });

    app.emit(by(AGENT, { name: "todo.updated", data: todo(1, USER) }));
    await settle();
    fireEvent.click(first(toasts()));
    await settle();
    expect(screen.queryAllByRole("alert").some((node) => !node.hasAttribute("data-ui-sdk-announcer"))).toBe(true);

    app.emit(status("b", "needs-you"));
    await vi.advanceTimersByTimeAsync(9000);
    await settle();
    expect(toasts()).toHaveLength(0);

    flag.stop();
    await vi.advanceTimersByTimeAsync(300);
    await settle();
    expect(names(toasts())).toEqual(["mason Needs you"]);
  });

  it("u9681a_the_caret_in_an_editor_or_input_within_three_seconds_is_busy", () => {
    const busy = createRoot(() => createBusy());
    const centre = document.body.appendChild(document.createElement("div"));
    const outside = document.body.appendChild(document.createElement("input"));

    centre.className = "centre-frame";

    const field = centre.appendChild(document.createElement("textarea"));
    const button = centre.appendChild(document.createElement("button"));

    expect(busy()).toBe(false);
    field.focus();
    expect(busy()).toBe(true);
    outside.focus();
    expect(busy()).toBe(false);
    button.focus();
    fireEvent.keyDown(button, { key: "j" });
    expect(busy()).toBe(true);
    vi.advanceTimersByTime(BUSY_MS - 1);
    expect(busy()).toBe(true);
    vi.advanceTimersByTime(1);
    expect(busy()).toBe(false);
    fireEvent.wheel(outside);
    expect(busy()).toBe(false);
    fireEvent.wheel(button);
    expect(busy()).toBe(true);
  });
});

describe("u9681b when the user is no longer busy", () => {
  it("u9681b_leaving_busy_shows_the_held_ones_one_at_a_time_and_none_is_lost", async () => {
    const flag = busyFlag();
    const { app, toasts } = await mountToasts(tree(), { busy: flag.busy });

    for (const id of ["a", "b", "c", "d"]) app.emit(status(id, "needs-you"));
    await settle();
    expect(toasts()).toHaveLength(1);
    flag.stop();
    await vi.advanceTimersByTimeAsync(300);
    await settle();


    const seen = new Set(names(toasts()));

    expect(toasts()).toHaveLength(3);
    expect(seen.has("And 1 more")).toBe(false);
    await vi.advanceTimersByTimeAsync(5000);
    await settle();

    for (const name of names(toasts())) seen.add(name);
    expect([...seen].sort()).toEqual(["mason Needs you", "pike Needs you", "scout Needs you", "wren Needs you"]);
  });

  it("u9681b_after_busy_new_events_stack_and_sound_as_u414", async () => {
    const flag = busyFlag();
    const { app, toasts, sounds } = await mountToasts(tree(), { busy: flag.busy });

    flag.stop();
    app.emit(status("a", "needs-you"));
    app.emit(status("b", "error"));
    await settle();
    expect(names(toasts())).toEqual(["mason", "scout Needs you"]);
    expect(sounds).toHaveLength(1);
  });

  it("u9681b_a_gone_target_shows_nothing", async () => {
    const { app, toasts } = await mountToasts(tree(), { busy: busyFlag().busy, todos: [todo(7, USER, "ship it")] });

    app.emit(status("a", "needs-you"));
    app.emit(by(AGENT, { name: "todo.updated", data: todo(7, USER, "ship it") }));
    await settle();
    app.emit(by(USER, { name: "todo.deleted", data: { id: 7 } }));
    await vi.advanceTimersByTimeAsync(5000);
    await settle();
    expect(toasts()).toHaveLength(0);
  });

  it("u9681b_idle_runs_no_busy_timer", async () => {
    await mountToasts(tree());
    await settle();

    const plain = vi.getTimerCount();

    cleanup();

    const before = vi.getTimerCount();

    await mountToasts(tree(), { busy: busyFlag().busy });
    await settle();
    expect(vi.getTimerCount() - before).toBeLessThanOrEqual(plain);
  });
});
