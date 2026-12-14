import { cleanup, fireEvent, render, screen, within } from "@solidjs/testing-library";
import { afterEach, describe, expect, it, vi } from "vitest";
import { NextSlot } from "./NextSlot";
import { copy } from "./copy";
import { queueOrder } from "../rail/attention";
import { agent, MINUTE, NOW } from "../testing/nodes";

afterEach(cleanup);

const waiting = (id: string, minutesAgo: number, weight: "quick" | "deep" = "deep") =>
  agent(id, "needs-you", "x", { status: { kind: "needs-you", label: "x", since: NOW - minutesAgo * MINUTE, finished: "0", waiting: { ask: "a", was_doing: "", keys: [], weight } } });

const queue = () => queueOrder([
  { path: "/api", name: "api", nodes: [waiting("slow", 9)], dismissed: () => false },
  { path: "/web", name: "web", nodes: [waiting("fast", 1, "quick"), waiting("mid", 4)], dismissed: () => false },
]);

describe("nj1 the Next slot", () => {
  it("nj1_the_slot_names_the_head_across_projects_by_weight_then_age", () => {
    render(() => <NextSlot queue={queue()} onNext={() => {}} onPick={() => {}} />);

    expect(screen.getByRole("button", { name: copy.nextName }).textContent).toBe(copy.next("fast", copy.quick));
    expect(screen.getByRole("button", { name: copy.queueCount(3) }).textContent).toBe(String(queue().length));
  });

  it("nj1_an_empty_queue_shows_nothing_and_moves_no_tab", () => {
    const { container } = render(() => <NextSlot queue={[]} onNext={() => {}} onPick={() => {}} />);

    expect(container.querySelectorAll("button")).toHaveLength(0);
  });

  it("nj1_the_count_button_opens_the_list_in_queue_order", async () => {
    const onPick = vi.fn();
    render(() => <NextSlot queue={queue()} onNext={() => {}} onPick={onPick} />);

    fireEvent.click(screen.getByRole("button", { name: "3 waiting" }));

    const list = await screen.findByRole("dialog", { name: "Waiting agents" });
    const rows = within(list).getAllByRole("button");

    expect(rows.map((row) => row.textContent)).toEqual(["web · fast · Quick", "api · slow · Deep", "web · mid · Deep"]);

    const api = rows.find((row) => row.textContent?.startsWith("api"));

    if (!api) throw new Error("the api row is missing");

    fireEvent.click(api);

    expect(onPick).toHaveBeenCalledWith(expect.objectContaining({ path: "/api" }));
  });
});
