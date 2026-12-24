import { cleanup, fireEvent, render, screen, waitFor, within } from "@solidjs/testing-library";
import { afterEach, expect, it, vi } from "vitest";
import { agent, NOW, MINUTE } from "../testing/nodes";
import { openTabs } from "../header/stripFixture";
import { AskQueue } from "./AskQueue";
import type { QueueProject } from "./waitingAsks";

afterEach(cleanup);

const at = (since: number, kind: "needs-you" | "error" | "blocked", label: string, name: string) =>
  agent(name, kind, label, { name, status: { kind, label, since, finished: "0" } });

const projects: QueueProject[] = [
  { path: "/a", name: "Alpha", nodes: [at(NOW - 5 * MINUTE, "needs-you", "Which branch?", "Door"), at(NOW - 9 * MINUTE, "blocked", "waits on Door", "Child")] },
  { path: "/b", name: "Beta", nodes: [at(NOW - 60 * MINUTE, "needs-you", "Ship it?", "Lead"), at(NOW - MINUTE, "error", "can't reach Door: stopped", "Worker")] },
];

const mount = (onOpen = vi.fn()) => {
  render(() => <AskQueue projects={projects} now={() => NOW} onOpen={onOpen} />);

  return onOpen;
};

const open = async () => {
  fireEvent.click(screen.getByRole("button", { name: "3 waiting" }));

  return within(await screen.findByRole("menu", { name: "Waiting" }));
};

it("oap7_the_queue_lists_one_row_per_holder_in_attention_order", async () => {
  mount();
  const list = await open();

  expect(list.getAllByRole("menuitem").map(row => row.textContent)).toEqual([
    expect.stringContaining("can't reach Door: stopped"),
    expect.stringContaining("Ship it?"),
    expect.stringContaining("Which branch?"),
  ]);
});

it("oap7_the_count_draws_the_kind_of_the_first_entry", () => {
  mount();
  const count = screen.getByRole("button", { name: "3 waiting" });

  expect(count.querySelector(".glyph")?.getAttribute("data-drawing")).toBe("cross");
});

it("oap7_a_row_leads_with_the_ask_then_agent_project_and_wait", async () => {
  const onOpen = mount();
  const list = await open();
  const row = list.getByRole("menuitem", { name: /Which branch/ });

  const parts = (element: Element) => [...element.children].map(part => part.className);

  expect(parts(row)).toEqual(["glyph ink", "ask-queue-ask", "ask-queue-meta"]);
  expect(parts(row.querySelector(".ask-queue-meta") ?? row)).toEqual(["ask-queue-agent", "ask-queue-project", "ask-queue-wait"]);
  fireEvent.click(row);
  expect(onOpen).toHaveBeenCalledWith(expect.objectContaining({ id: "Door", path: "/a" }));
});

it("oap7_esc_closes_and_returns_focus_to_the_count", async () => {
  mount();
  const count = screen.getByRole("button", { name: "3 waiting" });
  count.focus();
  await open();
  fireEvent.keyDown(document.activeElement ?? document.body, { key: "Escape" });
  await waitFor(() => expect(screen.queryByRole("menu")).toBeNull());
  expect(document.activeElement).toBe(count);
});

it("oap7_a_blocked_agent_has_no_row", async () => {
  mount();
  const list = await open();

  expect(list.getAllByRole("menuitem")).toHaveLength(3);
});

it("oap8_opening_and_closing_the_queue_sends_no_terminal_resize", async () => {
  const { app } = await openTabs({ api: [at(NOW, "needs-you", "Which branch?", "Door"), at(NOW, "needs-you", "Which tag?", "Other")], web: [] });
  const resizes = () => app.calls.filter(call => call.method === "terminal.resize").length;
  const before = resizes();
  const count = await screen.findByRole("button", { name: "2 waiting" });

  fireEvent.click(count);
  await waitFor(() => expect(count.getAttribute("aria-expanded")).toBe("true"));
  fireEvent.keyDown(document.activeElement ?? document.body, { key: "Escape" });
  await waitFor(() => expect(count.getAttribute("aria-expanded")).toBe("false"));
  expect(resizes()).toBe(before);
});
