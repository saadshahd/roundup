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
import { copy as railCopy } from "../rail/copy";
import { queueOrder } from "../rail/attention";
import { agent, MINUTE, NOW } from "../testing/nodes";
import { openTabs, path } from "./stripFixture";
import { answerPutAway } from "../testing/putAway";

afterEach(cleanup);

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
      done={() => ({ offered: () => false, run: () => {} })}
      onLater={() => {}}
    />
  ));

  return { items, onPick };
};

describe("nqb the Next queue bar", () => {
  it("nqb1_mark_done_and_later_take_the_shown_ask_off_the_queue", async () => {
    const { app } = await openTabs({
      api: [
        agent("a", "needs-you", "x"),
        agent("b", "needs-you", "y"),
        agent("c", "needs-you", "z"),
      ],
    });

    const daemon = app.of(path("api"));
    answerPutAway(daemon);

    await waitFor(() => expect(shownName()).toBe(copy.next("a", copy.deep)));
    fireEvent.click(screen.getByRole("button", { name: copy.settle }));
    await waitFor(() => expect(shownName()).toBe(copy.next("b", copy.deep)));

    fireEvent.click(screen.getByRole("button", { name: copy.snooze }));
    expect(app.menuLabels().filter((label) => label !== railCopy.snoozeMonday)).toEqual([railCopy.snoozeHour, railCopy.snoozeTomorrow, railCopy.snoozeOpen]);
    await app.pickMenu(railCopy.snoozeOpen);
    await waitFor(() => expect(shownName()).toBe(copy.next("c", copy.deep)));
    expect(
      daemon.calls.filter((call) => call.method === "rail.setLater").map((call) => call.params),
    ).toEqual([{ ids: ["b"], later: true, until: null }]);
    expect(
      daemon.calls.filter((call) => call.method === "rail.setSettled").map((call) => call.params),
    ).toEqual([{ ids: ["a"], settled: true }]);
    expect(
      daemon.calls.filter((call) => call.method === "terminal.write"),
    ).toEqual([]);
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
