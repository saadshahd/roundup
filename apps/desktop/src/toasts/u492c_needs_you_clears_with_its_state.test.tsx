import { cleanup } from "@solidjs/testing-library";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { agent } from "../testing/nodes";
import { mountToasts, status } from "./toastFixture";

const tree = () => [agent("a", "working", "x", { name: "scout" })];

const settle = async () => {
  await vi.advanceTimersByTimeAsync(0);
  await vi.advanceTimersToNextFrame();
};

beforeEach(() => vi.useFakeTimers());

afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

it("u492c_a_needs_you_toast_leaves_when_its_agent_stops_needing_you", async () => {
  const { app, toasts } = await mountToasts(tree());

  app.emit(status("a", "needs-you"));
  await settle();
  expect(toasts()).toHaveLength(1);

  app.emit(status("a", "idle"));
  await vi.advanceTimersByTimeAsync(1000);
  expect(toasts()).toHaveLength(0);
});

it("u492c_a_needs_you_kept_while_away_shows_nothing_once_cleared", async () => {
  const { app, toasts, setFront, comeBack } = await mountToasts(tree());

  setFront(false);
  app.emit(status("a", "needs-you"));
  app.emit(status("a", "idle"));
  await settle();
  comeBack();
  await settle();
  expect(toasts()).toHaveLength(0);
});
