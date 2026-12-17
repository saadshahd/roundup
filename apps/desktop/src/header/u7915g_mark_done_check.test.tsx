import { cleanup, fireEvent, screen, waitFor } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import { agent } from "../testing/nodes";
import { openTabs } from "./stripFixture";

afterEach(() => { cleanup(); localStorage.clear(); });

const check = () => screen.getByRole("button", { name: "Mark done" });

const row = (id: string): HTMLElement => {
  const found = document.querySelector<HTMLElement>(`.rail-row[data-id="${id}"]`);

  if (found === null) throw new Error(`no row ${id}`);

  return found;
};

const turns = (app: { calls: { method: string }[] }) => app.calls.map(call => call.method).filter(method => /^(agent|terminal)\.(send|write|stop|restart)|^message\.(?!list$)/.test(method));

it("u7915g_the_centre_bar_check_marks_the_selected_needs_you_done", async () => {
  const { app } = await openTabs({ api: [agent("a", "needs-you", "stays your call")] });

  fireEvent.click(row("a"));
  await waitFor(() => expect(check().hasAttribute("data-lit")).toBe(true));

  fireEvent.click(check());

  await waitFor(() => expect(row("a").getAttribute("data-kind")).toBe("idle"));
  expect(check().hasAttribute("data-lit")).toBe(false);
  expect(turns(app)).toEqual([]);
});

it("u7915g_the_centre_bar_check_is_dim_and_inert_otherwise", async () => {
  await openTabs({ api: [agent("a", "needs-you", "x"), agent("b", "working", "x")] });

  fireEvent.click(row("b"));
  await waitFor(() => expect(check().getAttribute("aria-disabled")).toBe("true"));
  fireEvent.click(check());

  expect(row("a").getAttribute("data-kind")).toBe("needs-you");
});

it("u7915g_the_window_bar_holds_no_mark_done_control", async () => {
  await openTabs({ api: [agent("a", "needs-you", "x")] });

  fireEvent.click(row("a"));
  await waitFor(() => expect(check().hasAttribute("data-lit")).toBe(true));

  expect(document.querySelector(".window-bar")?.querySelector(".mark-done-slot")).toBeNull();
});
