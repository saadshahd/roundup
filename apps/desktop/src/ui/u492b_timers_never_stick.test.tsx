import { cleanup, render, screen } from "@solidjs/testing-library";
import { afterEach, expect, it, vi } from "vitest";
import { createToast, ToastProvider } from "./Toast";

afterEach(() => { cleanup(); vi.useRealTimers(); });

const mount = () => {
  vi.useFakeTimers();
  const toast = createToast({ limit: 3, newestFirst: true });
  render(() => <ToastProvider toast={toast} label="Updates" />);

  return toast;
};

const cards = () => document.querySelectorAll('[data-slot="toast"]').length;

it("u492b_a_toast_closed_while_focused_leaves_later_toasts_timed", async () => {
  const toast = mount();
  toast.show({ id: "a", name: "First", content: "Shown" });
  await vi.advanceTimersToNextFrame();
  screen.getByRole("button", { name: "First Shown" }).focus();
  toast.activate("a");
  await vi.advanceTimersByTimeAsync(1000);
  expect(cards()).toBe(0);

  toast.show({ id: "b", name: "Second", content: "Shown" });
  await vi.advanceTimersByTimeAsync(6000);
  expect(cards()).toBe(0);
});

it("u492b_a_window_blur_undone_at_once_leaves_toasts_timed", async () => {
  const toast = mount();
  window.dispatchEvent(new Event("blur"));
  window.dispatchEvent(new Event("focus"));
  await vi.advanceTimersByTimeAsync(0);

  toast.show({ id: "a", name: "Notice", content: "Shown" });
  await vi.advanceTimersByTimeAsync(6000);
  expect(cards()).toBe(0);
});

it("u492b_an_untimed_toast_is_refused", () => {
  const toast = mount();
  expect(() => toast.show({ id: "a", name: "Stuck", content: "Forever", body: () => "Forever", duration: Number.POSITIVE_INFINITY })).toThrow();
});
