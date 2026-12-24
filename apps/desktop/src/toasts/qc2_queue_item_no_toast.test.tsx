import { cleanup } from "@solidjs/testing-library";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { agent, USER } from "../testing/nodes";
import { TOAST_AGENT as AGENT, by, mountToasts, status, toastTodo as todo } from "./toastFixture";

const tree = () => [agent("a", "working", "x", { name: "scout" }), agent("b", "working", "x", { name: "mason" })];

const settle = async () => {
  await vi.advanceTimersByTimeAsync(0);
  await vi.advanceTimersToNextFrame();
};

beforeEach(() => vi.useFakeTimers());

afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

describe("qc2 an item arrives with no toast and keeps its sound", () => {
  it.each(["needs-you", "error"] as const)("qc2_a_needs_you_or_error_arrival_plays_its_sound_and_makes_no_toast: %s", async (kind) => {
    const { app, toasts, sounds } = await mountToasts(tree(), { production: true });

    app.emit(status("a", kind));
    await settle();

    expect(toasts()).toHaveLength(0);
    expect(sounds).toHaveLength(1);
  });

  it("qc2_other_toasts_still_show", async () => {
    const { app, toasts, sounds } = await mountToasts(tree(), { production: true, todos: [todo(7, USER, "ship it")] });

    app.emit(by(AGENT, { name: "todo.updated", data: todo(7, USER, "ship it") }));
    await settle();

    expect(toasts().map((card) => card.textContent?.trim())).toEqual(['scout Changed Todo "ship it"']);
    expect(sounds).toHaveLength(1);
  });
});
