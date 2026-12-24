import { cleanup, fireEvent, render, screen, waitFor, within } from "@solidjs/testing-library";
import { createSignal, flush } from "solid-js";
import { afterEach, describe, expect, it, vi } from "vitest";
import { NextSlot } from "./NextSlot";
import { copy } from "./copy";
import { copy as inboxCopy } from "../inbox/copy";
import { queueEntries, type AttentionQueueItem, type QueueItem } from "../rail/attention";
import { agent, info, NOW } from "../testing/nodes";
import { openTabs } from "./stripFixture";

afterEach(() => {
  cleanup();
  vi.useRealTimers();
  document.documentElement.removeAttribute("style");
  localStorage.clear();
});

const asking = (id: string, age: number) =>
  agent(id, "needs-you", `ask ${id}`, { status: { kind: "needs-you", label: `ask ${id}`, since: NOW - age, finished: "0" } });

const terminalAsking = (id: string) =>
  info(id, { status: { kind: "needs-you", label: "password?", since: NOW, finished: "0" } });

const waiting = (ids: readonly string[], terminals: readonly string[] = []) =>
  queueEntries([{ path: "/p", name: "p", nodes: ids.map((id, at) => asking(id, 100 - at)), terminals: terminals.map(terminalAsking), dismissed: () => false }]);

const agentsIn = (entries: readonly AttentionQueueItem[]) => entries.filter((entry): entry is QueueItem => entry.kind === "agent");

const slot = (first: AttentionQueueItem[], doneDoes: "removes" | "nothing" = "removes") => {
  for (const [token, value] of [["--duration-tick", "420ms"], ["--duration-copy", "1500ms"]] as const) document.documentElement.style.setProperty(token, value);

  const [entries, setEntries] = createSignal(first);
  const [current, setCurrent] = createSignal<QueueItem | null>(null);
  const marked = vi.fn();
  const later = vi.fn();
  const picked = vi.fn();

  render(() => (
    <NextSlot
      queue={agentsIn(entries())}
      entries={entries()}
      current={current()}
      now={() => NOW}
      onPick={picked}
      onLater={later}
      done={item => ({
        offered: () => true,
        run: () => {
          marked(item.node.id);

          if (doneDoes === "removes") setEntries(all => all.filter(entry => entry.kind !== "agent" || entry.node.id !== item.node.id));
        },
      })}
    />
  ));

  const set = (next: AttentionQueueItem[]) => { setEntries(next); flush(); };

  return { set, setCurrent: (item: QueueItem) => { setCurrent(item); flush(); }, marked, later, picked };
};

const group = () => screen.getByRole("group", { name: copy.queue });

const shown = () => within(group()).queryByRole("button", { name: /^◉ Next:/ })?.getAttribute("aria-label") ?? null;

const named = (id: string) => copy.next(id, copy.deep);

const press = async (name: string) => {
  fireEvent.click(within(group()).getByRole("button", { name }));
  await Promise.resolve();
  flush();
};

const tick = () => group().querySelector(".next-tick");

const allClear = () => screen.queryByText(copy.allClear);

const count = (total: number) => within(group()).getByRole("button", { name: inboxCopy.askQueueCount(total) });

describe("wb2 the queue", () => {
  it("wb2_the_place_counts_terminals_and_the_arrows_walk_only_agents", () => {
    const entries = waiting(["a", "b"], ["t"]);
    const { picked, setCurrent } = slot(entries);

    expect(count(3).textContent).toBe(copy.place(1, 3));
    expect(within(group()).getAllByRole("button").map(button => button.getAttribute("aria-label"))).toEqual([named("a"), copy.previousAsk, inboxCopy.askQueueCount(3), copy.nextAsk, copy.moveToLater, copy.markDone]);
    expect(within(group()).getByRole("button", { name: copy.previousAsk }).getAttribute("aria-disabled")).toBe("true");
    fireEvent.click(within(group()).getByRole("button", { name: copy.previousAsk }));
    expect(picked).not.toHaveBeenCalled();

    const [, last] = agentsIn(entries);

    if (!last) throw new Error("the second ask is missing");

    setCurrent(last);
    expect(shown()).toBe(named("b"));
    expect(within(group()).getByRole("button", { name: copy.nextAsk }).getAttribute("aria-disabled")).toBe("true");
    fireEvent.click(within(group()).getByRole("button", { name: copy.nextAsk }));
    expect(picked).not.toHaveBeenCalled();
  });

  it("wb2_one_ask_has_no_arrows_or_count_and_terminals_alone_show_only_the_count", () => {
    const { set } = slot(waiting(["a"]));

    expect(within(group()).getAllByRole("button").map(button => button.getAttribute("aria-label"))).toEqual([named("a"), copy.moveToLater, copy.markDone]);

    set(waiting([], ["t", "u"]));
    expect(within(group()).getAllByRole("button").map(button => button.getAttribute("aria-label"))).toEqual([inboxCopy.askQueueCount(2)]);

    set([]);
    expect(screen.queryByRole("group", { name: copy.queue })).toBeNull();
  });

  it("wb2_the_ask_under_the_user_stays_until_they_leave_and_a_selection_still_shows", async () => {
    const { set, setCurrent } = slot(waiting(["b", "c"]));

    fireEvent.pointerEnter(group());
    set(waiting(["a", "b", "c"]));
    expect(shown()).toBe(named("b"));
    expect(count(3).textContent).toBe(copy.place(2, 3));

    const third = agentsIn(waiting(["a", "b", "c"]))[2];

    if (!third) throw new Error("the third ask is missing");

    setCurrent(third);
    expect(shown()).toBe(named("c"));

    cleanup();

    const next = slot(waiting(["b"]));

    fireEvent.pointerEnter(group());
    next.set(waiting(["a", "b"]));
    expect(shown()).toBe(named("b"));
    fireEvent.pointerLeave(group());
    await waitFor(() => expect(shown()).toBe(named("a")));
  });

  it("wb2_an_ask_cleared_elsewhere_leaves_with_no_check_and_no_all_clear", () => {
    const { set } = slot(waiting(["a", "b"]));

    set(waiting(["b"]));
    expect(shown()).toBe(named("b"));
    expect(tick()).toBeNull();

    set([]);
    expect(allClear()).toBeNull();
  });
});

describe("wb3 Mark done", () => {
  it("wb3_the_check_shows_over_the_leaving_ask_ignores_a_second_press_and_later_takes_the_next", async () => {
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });

    const { marked, later } = slot(waiting(["a", "b", "c"]));

    await press(copy.markDone);
    expect(tick()).not.toBeNull();
    expect(group().querySelector(".next-leaving[data-pinned]")).not.toBeNull();

    await press(copy.markDone);
    expect(marked.mock.calls).toEqual([["a"]]);

    await press(copy.moveToLater);
    expect(later.mock.calls[0]?.[0].node.id).toBe("b");

    vi.advanceTimersByTime(420);
    flush();
    expect(tick()).toBeNull();
    expect(group().querySelector(".next-leaving")).toBeNull();
    expect(shown()).toBe(named("b"));
  });

  it("wb3_a_press_that_clears_nothing_shows_no_check_then_or_later", async () => {
    const { set } = slot(waiting(["a", "b"]), "nothing");

    await press(copy.markDone);
    expect(tick()).toBeNull();

    set(waiting(["b"]));
    expect(tick()).toBeNull();
  });

  it("wb3_the_last_ask_ends_in_all_clear_for_1500ms_then_the_terminal_count_or_nothing", async () => {
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    slot(waiting(["a"]));

    await press(copy.markDone);
    vi.advanceTimersByTime(1499);
    flush();
    expect(allClear()).not.toBeNull();
    vi.advanceTimersByTime(1);
    flush();
    expect(screen.queryByRole("group", { name: copy.queue })).toBeNull();

    cleanup();
    slot(waiting(["a"], ["t"]));
    await press(copy.markDone);
    expect(allClear()).not.toBeNull();
    vi.advanceTimersByTime(1500);
    flush();
    expect(allClear()).toBeNull();
    expect(count(1)).toBeTruthy();
  });

  it("wb3_a_new_ask_ends_all_clear_at_once", async () => {
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });

    const { set } = slot(waiting(["a"]));

    await press(copy.markDone);
    set(waiting(["b"]));
    expect(allClear()).toBeNull();
    expect(shown()).toBe(named("b"));
  });

  it("wb3_mark_done_in_the_app_shows_the_check", async () => {
    await openTabs({ api: [agent("a", "needs-you", "x"), agent("b", "needs-you", "y")] });
    document.documentElement.style.setProperty("--duration-tick", "420ms");

    await waitFor(() => expect(shown()).toBe(named("a")));
    fireEvent.click(within(group()).getByRole("button", { name: copy.markDone }));
    await waitFor(() => expect(shown()).toBe(named("b")));
    expect(tick()).not.toBeNull();
  });
});
