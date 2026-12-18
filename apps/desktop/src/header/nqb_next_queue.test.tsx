import {
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@solidjs/testing-library";
import { afterEach, describe, expect, it, vi } from "vitest";
import { NextSlot } from "./NextSlot";
import { copy } from "./copy";
import { queueOrder } from "../rail/attention";
import { agent, MINUTE, NOW } from "../testing/nodes";
import { openTabs, path } from "./stripFixture";

afterEach(cleanup);

const HOUR = 60 * MINUTE;

const shownName = () =>
  screen
    .queryByRole("button", { name: /^◉ Next:/ })
    ?.getAttribute("aria-label") ?? null;

const queue = () =>
  queueOrder([
    {
      path: "/p",
      name: "p",
      nodes: [
        agent("first", "needs-you", "a", {
          status: {
            kind: "needs-you",
            label: "a",
            since: NOW - 3 * MINUTE,
            finished: "0",
          },
        }),
        agent("middle", "needs-you", "b", {
          status: {
            kind: "needs-you",
            label: "b",
            since: NOW - 2 * MINUTE,
            finished: "0",
          },
        }),
        agent("last", "error", "c", {
          status: {
            kind: "error",
            label: "c",
            since: NOW - MINUTE,
            finished: "0",
          },
        }),
      ],
      dismissed: () => false,
    },
  ]);

const slot = (at: number | null) => {
  const items = queue();
  const onPick = vi.fn();
  render(() => (
    <NextSlot
      queue={items}
      current={at === null ? null : (items[at] ?? null)}
      now={() => NOW}
      onPick={onPick}
      onDismiss={() => {}}
      done={() => ({ offered: () => false, run: () => {} })}
      onSnooze={() => {}}
    />
  ));

  return { items, onPick };
};

describe("nqb the Next queue bar", () => {
  it("nqb1_the_moves_take_the_shown_ask_off_the_queue_and_snooze_it_three_hours", async () => {
    const { app } = await openTabs({
      api: [
        agent("a", "needs-you", "x"),
        agent("b", "needs-you", "y"),
        agent("c", "needs-you", "z"),
      ],
    });

    const daemon = app.of(path("api"));

    await waitFor(() => expect(shownName()).toBe(copy.next("a", copy.deep)));
    fireEvent.click(screen.getByRole("button", { name: copy.dismissAsk }));
    await waitFor(() => expect(shownName()).toBe(copy.next("b", copy.deep)));

    fireEvent.click(screen.getByRole("button", { name: copy.markDone }));
    await waitFor(() => expect(shownName()).toBe(copy.next("c", copy.deep)));

    const before = Date.now();
    fireEvent.click(
      screen.getByRole("button", { name: copy.snoozeThreeHours }),
    );
    const after = Date.now();

    await waitFor(() =>
      expect(
        daemon.calls.filter((call) => call.method === "agent.snooze"),
      ).toHaveLength(1),
    );
    const params = daemon.calls.find((call) => call.method === "agent.snooze")?.params;

    expect(params).toEqual({ id: "c", until: expect.any(Number) });
    expect(params).toHaveProperty("until", expect.toSatisfy((until: number) => until >= before + 3 * HOUR && until <= after + 3 * HOUR));
    expect(
      daemon.calls.filter(
        (call) =>
          call.method === "terminal.write",
      ),
    ).toEqual([]);
  });

  it("nqb1_snooze_is_inert_on_an_error_ask", () => {
    const items = queueOrder([{ path: "/p", name: "p", nodes: [agent("broke", "error", "x")], dismissed: () => false }]);
    render(() => <NextSlot queue={items} now={() => NOW} onPick={() => {}} onDismiss={() => {}} done={() => ({ offered: () => false, run: () => {} })} onSnooze={() => {}} />);

    expect(screen.getByRole("button", { name: copy.snoozeThreeHours }).getAttribute("aria-disabled")).toBe("true");
  });

  it("nqb2_the_slot_shows_the_selected_ask_and_the_arrows_stop_at_the_ends", () => {
    const { items, onPick } = slot(2);

    expect(shownName()).toBe(copy.next(items[2]?.node.name ?? "", copy.deep));
    expect(
      screen
        .getByRole("button", { name: copy.nextAsk })
        .getAttribute("aria-disabled"),
    ).toBe("true");
    fireEvent.click(screen.getByRole("button", { name: copy.nextAsk }));
    expect(onPick).not.toHaveBeenCalled();

    fireEvent.click(screen.getByRole("button", { name: copy.previousAsk }));
    expect(onPick).toHaveBeenCalledWith(
      items[1],
    );
    cleanup();

    slot(null);
    expect(shownName()).toBe(copy.next(queue()[0]?.node.name ?? "", copy.deep));
    expect(
      screen
        .getByRole("button", { name: copy.previousAsk })
        .getAttribute("aria-disabled"),
    ).toBe("true");
  });
});
