import { cleanup, fireEvent, render, screen, waitFor, within } from "@solidjs/testing-library";
import { afterEach, expect, it, vi } from "vitest";
import { agent, NOW, MINUTE } from "../testing/nodes";
import { mountNavigation } from "../testing/navigationFixture";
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

  return within(await screen.findByRole("dialog", { name: "Waiting asks" }));
};

it("oap7_the_queue_lists_one_row_per_holder_in_attention_order", async () => {
  mount();
  const list = await open();

  expect(list.getAllByRole("button").map(row => row.textContent)).toEqual([
    expect.stringContaining("can't reach Door: stopped"),
    expect.stringContaining("Ship it?"),
    expect.stringContaining("Which branch?"),
  ]);
});

it("oap7_a_row_leads_with_the_ask_then_agent_project_and_wait", async () => {
  const onOpen = mount();
  const list = await open();
  const row = list.getByRole("button", { name: /Which branch/ });

  expect([...row.children].map(part => part.className)).toEqual(["glyph ink", "ask-queue-ask", "ask-queue-agent", "ask-queue-project", "ask-queue-wait"]);
  fireEvent.click(row);
  expect(onOpen).toHaveBeenCalledWith(expect.objectContaining({ id: "Door", path: "/a" }));
});

it("oap7_esc_closes_and_returns_focus_to_the_count", async () => {
  mount();
  const count = screen.getByRole("button", { name: "3 waiting" });
  count.focus();
  await open();
  fireEvent.keyDown(document.activeElement ?? document.body, { key: "Escape" });
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  expect(document.activeElement).toBe(count);
});

it("oap7_a_blocked_agent_has_no_row", async () => {
  mount();
  const list = await open();

  expect(list.getAllByRole("button")).toHaveLength(3);
});

it("oap8_opening_and_closing_the_queue_sends_no_terminal_resize", async () => {
  const m = await mountNavigation();
  const resizes = () => m.app.of("/p").calls.filter(call => call.method === "terminal.resize").length;
  const before = resizes();
  const rail = [at(NOW, "needs-you", "Which branch?", "Door")];

  render(() => <AskQueue projects={[{ path: "/p", name: "p", nodes: rail }]} now={() => NOW} onOpen={() => {}} />);
  const count = screen.getByRole("button", { name: "1 waiting" });
  fireEvent.click(count);
  await waitFor(() => expect(count.getAttribute("aria-expanded")).toBe("true"));
  fireEvent.keyDown(document.activeElement ?? document.body, { key: "Escape" });
  await waitFor(() => expect(count.getAttribute("aria-expanded")).toBe("false"));
  expect(resizes()).toBe(before);
});
