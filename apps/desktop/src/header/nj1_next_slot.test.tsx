import { cleanup, fireEvent, render, screen, within } from "@solidjs/testing-library";
import { afterEach, describe, expect, it, vi } from "vitest";
import { NextSlot } from "./NextSlot";
import { copy } from "./copy";
import { queueOrder } from "../rail/attention";
import { agent, MINUTE, NOW } from "../testing/nodes";

afterEach(cleanup);

const moves = { onDismiss: () => {}, done: () => undefined, onSnooze: () => {} };

const waiting = (
  id: string,
  minutesAgo: number,
  weight: "quick" | "deep" = "deep",
) =>
  agent(id, "needs-you", `ask-${id}`, {
    status: {
      kind: "needs-you",
      label: `ask-${id}`,
      since: NOW - minutesAgo * MINUTE,
      finished: "0",
      waiting: { ask: `ask-${id}`, was_doing: "", keys: [], weight },
    },
  });

const queue = () =>
  queueOrder([
    {
      path: "/api",
      name: "api",
      nodes: [waiting("slow", 9)],
      dismissed: () => false,
    },
    {
      path: "/web",
      name: "web",
      nodes: [waiting("fast", 1, "quick"), waiting("mid", 4)],
      dismissed: () => false,
    },
  ]);

describe("nj1 the Next slot", () => {
  it("nj1_the_slot_names_the_head_across_projects_by_weight_then_age", () => {
    const items = queue();
    render(() => <NextSlot queue={items} now={() => NOW} onPick={() => {}} {...moves} />);

    expect(
      screen.getByRole("button", { name: copy.next("fast", copy.quick) }).textContent,
    ).toBe(`fast${copy.quick}`);
    expect(screen.getByRole("button", { name: "3 waiting" }).textContent).toBe(String(items.length));
  });

  it("nj1_an_empty_queue_shows_nothing_and_moves_no_tab", () => {
    const { container } = render(() => (
      <NextSlot queue={[]} now={() => NOW} onPick={() => {}} {...moves} />
    ));

    expect(container.querySelectorAll("button")).toHaveLength(0);
    expect(container.textContent).toBe("");
  });

  it("nj1_the_count_button_opens_the_list_in_queue_order", async () => {
    const onPick = vi.fn();
    render(() => <NextSlot queue={queue()} now={() => NOW} onPick={onPick} {...moves} />);

    fireEvent.click(screen.getByRole("button", { name: "3 waiting" }));

    const list = await screen.findByRole("menu", { name: "Waiting" });
    const rows = within(list).getAllByRole("menuitem");

    expect(rows.map((row) => row.textContent)).toEqual([
      expect.stringContaining("fastwebQuick"),
      expect.stringContaining("slowapiDeep"),
      expect.stringContaining("midwebDeep"),
    ]);

    const slow = rows.find((row) => row.textContent?.includes("slow"));

    if (!slow) throw new Error("the slow row is missing");

    fireEvent.click(slow);
    expect(onPick).toHaveBeenCalledWith(expect.objectContaining({ path: "/api", node: expect.objectContaining({ id: "slow" }) }));
  });
});
