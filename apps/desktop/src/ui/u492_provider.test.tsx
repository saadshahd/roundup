import { cleanup, fireEvent, render, screen } from "@solidjs/testing-library";
import { afterEach, expect, it, vi } from "vitest";
import { createToast, ToastProvider } from "./Toast";

afterEach(() => { cleanup(); vi.useRealTimers(); });

it("u492_hover_resumes_from_time_left_and_focus_holds_nothing", async () => {
  vi.useFakeTimers();
  const toast = createToast({ limit: 3, newestFirst: true });
  render(() => <ToastProvider toast={toast} label="Updates" />);
  toast.show({ id: "agent", name: "Agent", content: "Needs you" });
  await vi.advanceTimersByTimeAsync(2000);
  const card = screen.getByRole("button", { name: "Agent Needs you" });
  fireEvent.pointerEnter(screen.getByRole("region"));
  card.focus();
  await vi.advanceTimersByTimeAsync(60_000);
  expect(screen.queryAllByRole("listitem")).toHaveLength(1);
  fireEvent.pointerLeave(screen.getByRole("region"));
  await vi.advanceTimersByTimeAsync(2900);
  expect(screen.queryAllByRole("listitem")).toHaveLength(1);
  await vi.advanceTimersByTimeAsync(100 + 200);
  expect(screen.queryAllByRole("listitem")).toHaveLength(0);
  expect(vi.getTimerCount()).toBe(0);
});

it.each([["key", 0], ["pointer", 1]] as const)("u492_configurable_provider_lifecycle_%s", async (source, detail) => {
  vi.useFakeTimers();
  const activate = vi.fn();
  const toast = createToast({ limit: 3, newestFirst: true, onActivate: activate });
  render(() => <ToastProvider toast={toast} label="Updates" />);
  toast.show({ id: "a", name: "Old", content: "First" });
  toast.show({ id: "a", name: "Updated", content: "Changed" });
  await vi.advanceTimersToNextFrame();
  expect(screen.getAllByRole("listitem")).toHaveLength(1);
  fireEvent.click(screen.getByRole("button", { name: "Updated Changed" }), { detail });
  await vi.advanceTimersByTimeAsync(200);
  expect(activate).toHaveBeenCalledExactlyOnceWith("a", source);
  expect(screen.queryByRole("listitem")).toBeNull();
});

